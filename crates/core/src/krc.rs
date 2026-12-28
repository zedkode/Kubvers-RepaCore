//! KRC1 container. Layout (all integers little-endian), specified in docs/format/krc1.md:
//! header (64 bytes) | sections | end marker (12 bytes).

use crate::{Error, Limits, Result, corrupt};
use std::io::{Seek, SeekFrom, Write};

pub const MAGIC: &[u8; 4] = b"KRC1";
pub const END: &[u8; 4] = b"KRCE";
pub const FORMAT_VERSION: u16 = 1;
pub const HEADER_LEN: usize = 64;
pub const SECTION_HEAD: usize = 13;
pub const TRAILER_LEN: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Engine {
    Classic = 1,
    Experimental = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    Standalone = 0,
    Shared = 1,
}

#[derive(Debug, Clone)]
pub struct Header {
    pub engine: Engine,
    pub mode: Mode,
    pub flags: u32,
    pub engine_version: u16,
    pub original_size: u64,
    pub sha256: [u8; 32],
}

impl Header {
    fn encode(&self, sections: u32) -> [u8; HEADER_LEN] {
        let mut h = [0u8; HEADER_LEN];
        h[..4].copy_from_slice(MAGIC);
        h[4..6].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
        h[6] = self.engine as u8;
        h[7] = self.mode as u8;
        h[8..12].copy_from_slice(&self.flags.to_le_bytes());
        h[12..14].copy_from_slice(&self.engine_version.to_le_bytes());
        h[16..24].copy_from_slice(&self.original_size.to_le_bytes());
        h[24..56].copy_from_slice(&self.sha256);
        h[56..60].copy_from_slice(&sections.to_le_bytes());
        let crc = crc32fast::hash(&h[..60]);
        h[60..].copy_from_slice(&crc.to_le_bytes());
        h
    }
}

pub struct Writer<W: Write + Seek> {
    w: W,
    count: u32,
    len: u64,
}

impl<W: Write + Seek> Writer<W> {
    pub fn new(mut w: W) -> Result<Self> {
        w.write_all(&[0; HEADER_LEN])?;
        Ok(Self { w, count: 0, len: HEADER_LEN as u64 })
    }

    pub fn section(&mut self, tag: u8, payload: &[u8]) -> Result<()> {
        self.w.write_all(&[tag])?;
        self.w.write_all(&(payload.len() as u64).to_le_bytes())?;
        self.w.write_all(&crc32fast::hash(payload).to_le_bytes())?;
        self.w.write_all(payload)?;
        self.count += 1;
        self.len += (SECTION_HEAD + payload.len()) as u64;
        Ok(())
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Writes the end marker, then the header, so an interrupted write never looks valid.
    pub fn finish(mut self, header: &Header) -> Result<(W, u64)> {
        let total = self.len + TRAILER_LEN as u64;
        self.w.write_all(END)?;
        self.w.write_all(&total.to_le_bytes())?;
        self.w.seek(SeekFrom::Start(0))?;
        self.w.write_all(&header.encode(self.count))?;
        self.w.flush()?;
        Ok((self.w, total))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Section<'a> {
    pub tag: u8,
    pub payload: &'a [u8],
    crc: u32,
}

impl<'a> Section<'a> {
    /// The payload after its checksum has been verified.
    pub fn checked(&self) -> Result<&'a [u8]> {
        if crc32fast::hash(self.payload) != self.crc {
            return corrupt(format!("section tag {} fails its checksum", self.tag));
        }
        Ok(self.payload)
    }
}

pub struct Archive<'a> {
    pub header: Header,
    pub sections: Vec<Section<'a>>,
    pub total_len: u64,
}

fn le<const N: usize>(b: &[u8], at: usize) -> [u8; N] {
    let mut a = [0; N];
    a.copy_from_slice(&b[at..at + N]);
    a
}

impl<'a> Archive<'a> {
    pub fn parse(data: &'a [u8], limits: &Limits) -> Result<Self> {
        if data.len() < 4 || &data[..4] != MAGIC {
            return corrupt("not a KRC1 file");
        }
        if data.len() < HEADER_LEN + TRAILER_LEN {
            return Err(Error::Truncated("header".into()));
        }
        if crc32fast::hash(&data[..60]) != u32::from_le_bytes(le(data, 60)) {
            return corrupt("header checksum");
        }
        let version = u16::from_le_bytes(le(data, 4));
        if version != FORMAT_VERSION {
            return Err(Error::Unsupported(format!("KRC format version {version}")));
        }
        let engine = match data[6] {
            1 => Engine::Classic,
            2 => Engine::Experimental,
            e => return Err(Error::Unsupported(format!("engine {e}"))),
        };
        let mode = match data[7] {
            0 => Mode::Standalone,
            1 => Mode::Shared,
            m => return Err(Error::Unsupported(format!("mode {m}"))),
        };
        let header = Header {
            engine,
            mode,
            flags: u32::from_le_bytes(le(data, 8)),
            engine_version: u16::from_le_bytes(le(data, 12)),
            original_size: u64::from_le_bytes(le(data, 16)),
            sha256: le(data, 24),
        };
        if header.original_size > limits.output {
            return Err(Error::Limit(format!("original size {} bytes", header.original_size)));
        }
        let count = u32::from_le_bytes(le(data, 56));
        let end = data.len() - TRAILER_LEN;
        if &data[end..end + 4] != END || u64::from_le_bytes(le(data, end + 4)) != data.len() as u64 {
            return Err(Error::Truncated("end marker missing or wrong length".into()));
        }
        let mut sections = Vec::new();
        let mut at = HEADER_LEN;
        for _ in 0..count {
            if end - at < SECTION_HEAD {
                return Err(Error::Truncated("section header".into()));
            }
            let len = u64::from_le_bytes(le(data, at + 1));
            let crc = u32::from_le_bytes(le(data, at + 9));
            let start = at + SECTION_HEAD;
            if len > (end - start) as u64 {
                return Err(Error::Truncated("section payload".into()));
            }
            let stop = start + len as usize;
            sections.push(Section { tag: data[at], payload: &data[start..stop], crc });
            at = stop;
        }
        if at != end {
            return corrupt("bytes between the last section and the end marker");
        }
        Ok(Self { header, sections, total_len: data.len() as u64 })
    }

    pub fn all(&self, tag: u8) -> impl Iterator<Item = &Section<'a>> {
        self.sections.iter().filter(move |s| s.tag == tag)
    }

    /// The single section with this tag.
    pub fn one(&self, tag: u8) -> Result<&'a [u8]> {
        let mut it = self.all(tag);
        match (it.next(), it.next()) {
            (Some(s), None) => s.checked(),
            (None, _) => corrupt(format!("section {tag} is missing")),
            _ => corrupt(format!("section {tag} appears twice")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample() -> Vec<u8> {
        let mut w = Writer::new(Cursor::new(Vec::new())).unwrap();
        w.section(7, b"hello").unwrap();
        w.section(9, b"").unwrap();
        let h = Header {
            engine: Engine::Classic,
            mode: Mode::Standalone,
            flags: 3,
            engine_version: 1,
            original_size: 5,
            sha256: [7; 32],
        };
        w.finish(&h).unwrap().0.into_inner()
    }

    #[test]
    fn round_trip() {
        let bytes = sample();
        let a = Archive::parse(&bytes, &Limits::default()).unwrap();
        assert_eq!(a.header.original_size, 5);
        assert_eq!(a.one(7).unwrap(), b"hello");
        assert!(a.one(8).is_err());
    }

    #[test]
    fn every_truncation_and_every_flipped_bit_is_detected() {
        let bytes = sample();
        for n in 0..bytes.len() {
            assert!(Archive::parse(&bytes[..n], &Limits::default()).is_err(), "cut at {n}");
        }
        for bit in 0..bytes.len() * 8 {
            let mut b = bytes.clone();
            b[bit / 8] ^= 1 << (bit % 8);
            let ok = Archive::parse(&b, &Limits::default())
                .and_then(|a| Ok(a.one(7)?.to_vec() == b"hello" && a.one(9)?.is_empty()));
            assert!(!matches!(ok, Ok(true)), "bit {bit} went unnoticed");
        }
    }
}
