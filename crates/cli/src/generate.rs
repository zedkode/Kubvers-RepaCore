//! Deterministic synthetic inputs. `Random` is SHA-256 in counter mode, which no detector models.

use anyhow::Result;
use repacore_core::io::{AtomicFile, sha256};
use std::io::Write;
use std::path::Path;

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Kind {
    Zeros,
    Ones,
    Periodic,
    BitPeriodic,
    Counter32,
    Quadratic,
    Lcg64,
    Xorshift64,
    Splitmix64,
    Random,
    Text,
    Json,
    Csv,
    Xml,
    Video,
}

// Part of the published measurements: another vocabulary would give other files and other sizes.
const WORDS: &[&str] = &[
    "bloc",
    "banda",
    "cadru",
    "program",
    "memorie",
    "cheie",
    "valoare",
    "pozitie",
    "sursa",
    "ordine",
    "fisier",
    "secventa",
    "imagine",
    "sunet",
    "pixel",
    "cod",
    "numar",
    "referinta",
    "original",
    "exact",
    "bit",
    "lungime",
];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// Skewed choice, so words follow a rough Zipf law.
    fn pick(&mut self, n: usize) -> usize {
        let u = (self.next() >> 40) as usize;
        let v = (self.next() >> 40) as usize;
        (((u * v) >> 24) * n) >> 24
    }
}

pub fn write(kind: Kind, size: u64, output: &Path) -> Result<()> {
    let mut file = AtomicFile::create(output, false)?;
    let w = file.writer();
    let mut left = size;
    let mut rng = Rng(7);
    let mut n = 0u64;
    let mut state = 0x1234_5678_9abc_def1u64;
    let mut buf = Vec::with_capacity(1 << 17);
    while left > 0 {
        buf.clear();
        while buf.len() < 1 << 16 {
            match kind {
                Kind::Zeros => buf.resize(1 << 16, 0),
                Kind::Ones => buf.resize(1 << 16, 0xff),
                Kind::Periodic => buf.extend_from_slice(b"Kubvers RepaCore: 37-byte test cycle."),
                Kind::BitPeriodic => {
                    // A 13-bit pattern that never lines up with byte boundaries.
                    let mut b = 0;
                    for _ in 0..8 {
                        b = b << 1 | (0b1_0110_0111_0100u32 >> (n % 13) & 1) as u8;
                        n += 1;
                    }
                    buf.push(b);
                }
                Kind::Counter32 => {
                    buf.extend_from_slice(&(n as u32).to_le_bytes());
                    n += 1;
                }
                Kind::Quadratic => {
                    let v = (n as u32).wrapping_mul(n as u32).wrapping_mul(3).wrapping_add(17);
                    buf.extend_from_slice(&v.to_le_bytes());
                    n += 1;
                }
                Kind::Lcg64 => {
                    state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    buf.extend_from_slice(&state.to_le_bytes());
                }
                Kind::Xorshift64 => {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    buf.extend_from_slice(&state.to_le_bytes());
                }
                Kind::Splitmix64 => buf.extend_from_slice(&rng.next().to_le_bytes()),
                Kind::Random => {
                    buf.extend_from_slice(&sha256(&n.to_le_bytes()));
                    n += 1;
                }
                Kind::Text => {
                    buf.extend_from_slice(WORDS[rng.pick(WORDS.len())].as_bytes());
                    buf.extend_from_slice(if rng.next().is_multiple_of(11) { b".\n" } else { b" " });
                }
                Kind::Json => {
                    let (a, b) = (WORDS[rng.pick(WORDS.len())], rng.next() % 10_000);
                    writeln!(buf, "{{\"id\":{n},\"nume\":\"{a}\",\"scor\":{b},\"activ\":{}}}", b % 3 == 0)?;
                    n += 1;
                }
                Kind::Csv => {
                    let (a, b) = (WORDS[rng.pick(WORDS.len())], rng.next() % 100_000);
                    writeln!(buf, "{n},{a},{}.{:02},2026-12-{:02}", b / 100, b % 100, n / 5000 % 28 + 1)?;
                    n += 1;
                }
                Kind::Xml => {
                    let (a, b) = (WORDS[rng.pick(WORDS.len())], rng.next() % 1000);
                    writeln!(buf, "  <element id=\"{n}\"><tip>{a}</tip><valoare>{b}</valoare></element>")?;
                    n += 1;
                }
                Kind::Video => {
                    // 976 x 640 RGB frames of flat tiles that move every fourth frame.
                    let (x, y, f) = (n % 976, n / 976 % 640, n / (976 * 640));
                    let t = ((x + f / 4 * 16) / 48 * 7 + y / 32 * 13) as u8;
                    buf.extend_from_slice(&[t, t.wrapping_mul(3), 255 - t]);
                    n += 1;
                }
            }
        }
        let k = left.min(buf.len() as u64) as usize;
        w.write_all(&buf[..k])?;
        left -= k as u64;
    }
    file.commit()?;
    Ok(())
}
