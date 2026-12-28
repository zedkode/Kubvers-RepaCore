//! Entropy coders behind one interface. A coded buffer does not store its own length: the caller
//! knows it, passes it back and thereby bounds what a damaged archive can make the decoder produce.

pub mod arith;
pub mod cm;
mod huffman;
pub mod logistic;
mod rans;
mod rle;

use repacore_core::{Result, corrupt};
use std::io::Read;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Codec {
    Raw = 0,
    Rle = 1,
    Huffman = 2,
    Rans = 3,
    /// Adaptive binary arithmetic coding, order 0.
    Arith = 4,
    /// Adaptive binary range coding with the previous byte as context.
    Range = 5,
    /// Context mixing: orders 0 to 6, words and long matches.
    Cm = 6,
    Zstd = 7,
    Lzma = 8,
    Brotli = 9,
}

impl Codec {
    pub const ALL: [Self; 10] = [
        Self::Raw,
        Self::Rle,
        Self::Huffman,
        Self::Rans,
        Self::Arith,
        Self::Range,
        Self::Cm,
        Self::Zstd,
        Self::Lzma,
        Self::Brotli,
    ];

    pub fn from_id(id: u8) -> Result<Self> {
        match Self::ALL.get(id as usize) {
            Some(&c) => Ok(c),
            None => corrupt(format!("unknown entropy codec {id}")),
        }
    }

    pub fn encode(self, data: &[u8]) -> Result<Vec<u8>> {
        Ok(match self {
            Self::Raw => data.to_vec(),
            Self::Rle => rle::encode(data),
            Self::Huffman => huffman::encode(data),
            Self::Rans => rans::encode(data),
            Self::Arith => arith::encode_bytes(data, false),
            Self::Range => arith::encode_bytes(data, true),
            Self::Cm => cm::encode(data),
            Self::Zstd => zstd::bulk::compress(data, 19)?,
            Self::Lzma => {
                let mut o = Vec::new();
                liblzma::bufread::XzEncoder::new_stream(data, lzma_stream(data.len())?).read_to_end(&mut o)?;
                o
            }
            Self::Brotli => {
                let mut o = Vec::new();
                brotli::CompressorReader::new(data, 1 << 16, 11, 24).read_to_end(&mut o)?;
                o
            }
        })
    }

    /// Decodes exactly `len` bytes; anything else is an error.
    pub fn decode(self, data: &[u8], len: usize) -> Result<Vec<u8>> {
        let out = match self {
            Self::Raw => data.to_vec(),
            Self::Rle => rle::decode(data, len)?,
            Self::Huffman => huffman::decode(data, len)?,
            Self::Rans => rans::decode(data, len)?,
            Self::Arith => arith::decode_bytes(data, len, false),
            Self::Range => arith::decode_bytes(data, len, true),
            Self::Cm => cm::decode(data, len),
            Self::Zstd => bounded(zstd::Decoder::new(data)?, len)?,
            Self::Lzma => {
                // Dictionaries of up to 64 MiB are written; a stream that asks for more is refused.
                let s = liblzma::stream::Stream::new_stream_decoder(80 << 20, 0)
                    .map_err(|e| repacore_core::Error::Unsupported(format!("lzma: {e}")))?;
                bounded(liblzma::bufread::XzDecoder::new_stream(data, s), len)?
            }
            Self::Brotli => bounded(brotli::Decompressor::new(data, 1 << 16), len)?,
        };
        if out.len() != len { corrupt(format!("{self:?} stream has the wrong length")) } else { Ok(out) }
    }
}

fn bounded(r: impl Read, len: usize) -> Result<Vec<u8>> {
    let mut o = Vec::with_capacity(len.min(1 << 24));
    r.take(len as u64 + 1).read_to_end(&mut o)?;
    Ok(o)
}

/// xz without its own checksum (KRC has one) and with a dictionary no larger than the data.
fn lzma_stream(len: usize) -> Result<liblzma::stream::Stream> {
    use liblzma::stream::{Check, Filters, LzmaOptions, Stream};
    let bad = |e: liblzma::stream::Error| repacore_core::Error::Unsupported(format!("lzma: {e}"));
    let mut o = LzmaOptions::new_preset(9 | 1 << 31).map_err(bad)?;
    o.dict_size((len.next_power_of_two() as u32).clamp(4096, 64 << 20));
    let mut f = Filters::new();
    f.lzma2(&o);
    Stream::new_stream_encoder(&f, Check::None).map_err(bad)
}

/// Order-0 entropy in bits per byte.
pub fn entropy(data: &[u8]) -> f64 {
    let mut n = [0u64; 256];
    data.iter().for_each(|&b| n[b as usize] += 1);
    let t = data.len() as f64;
    n.iter().filter(|&&c| c > 0).map(|&c| -(c as f64) * (c as f64 / t).log2()).sum::<f64>() / t.max(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn samples() -> Vec<Vec<u8>> {
        let text = b"Kubvers RepaCore stores every distinct block once. ".repeat(200);
        let mut x = 88172645463325252u64;
        let noise: Vec<u8> = (0..20_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        let skew = noise.iter().map(|b| b.leading_zeros() as u8).collect();
        vec![vec![], vec![7], vec![0; 100_000], text, noise, skew, (0..=255).collect(), vec![1, 2]]
    }

    #[test]
    fn every_codec_restores_every_sample() {
        for c in Codec::ALL {
            for s in samples() {
                let e = c.encode(&s).unwrap();
                assert_eq!(c.decode(&e, s.len()).unwrap(), s, "{c:?} on {} bytes", s.len());
            }
        }
    }

    #[test]
    fn modelling_beats_order_zero_on_text() {
        let t = &samples()[3];
        let size = |c: Codec| c.encode(t).unwrap().len();
        assert!(size(Codec::Cm) < size(Codec::Range) && size(Codec::Range) < size(Codec::Huffman));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]
        #[test]
        fn random_input_round_trips(v in prop::collection::vec(any::<u8>(), 0..3000), rep in 1usize..4) {
            let v = v.repeat(rep);
            for c in Codec::ALL {
                prop_assert_eq!(c.decode(&c.encode(&v).unwrap(), v.len()).unwrap(), v.clone());
            }
        }

        #[test]
        fn garbage_never_panics(v in prop::collection::vec(any::<u8>(), 0..400), len in 0usize..5000) {
            for c in Codec::ALL {
                let _ = c.decode(&v, len);
            }
        }
    }
}
