//! RepaCore Experimental: finds structure in a file, describes it as a graph of leaves, and codes
//! every leaf with whatever proved smallest. See docs/architecture/experimental.md.

mod engine;
mod layout;
mod leaf;
mod lru;
mod select;

pub use engine::{Info, LEAF, Shared, Store, Tick, compress, decompress, embed, inspect};
pub use layout::{Base, External, Known};
pub use leaf::{Kind, decode_alone};
pub use select::pack;

use repacore_core::{Error, Limits, Result};
use repacore_dag::chunk::Cutting;
use repacore_entropy::Codec;
use std::collections::BTreeMap;
use std::time::Instant;

pub const ENGINE_VERSION: u16 = 1;

/// Algorithms that can be switched on and off one by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts(u32);

impl Parts {
    pub const NAMES: [&str; 16] = [
        "rle",
        "huffman",
        "rans",
        "arith",
        "range",
        "cm",
        "zstd",
        "lzma",
        "brotli",
        "math",
        "dedup",
        "hierarchy",
        "delta",
        "dictionary",
        "transforms",
        "video",
    ];
    pub const ALL: Self = Self((1 << Self::NAMES.len()) - 1);
    pub const NONE: Self = Self(0);

    pub fn named(name: &str) -> Result<Self> {
        match Self::NAMES.iter().position(|n| *n == name) {
            Some(i) => Ok(Self(1 << i)),
            None => Err(Error::Unsupported(format!("no algorithm {name}; known: {}", Self::NAMES.join(", ")))),
        }
    }

    pub fn has(self, name: &str) -> bool {
        Self::named(name).is_ok_and(|p| self.0 & p.0 != 0)
    }

    pub fn codec(self, c: Codec) -> bool {
        c == Codec::Raw || self.0 >> (c as u8 - 1) & 1 == 1
    }

    #[must_use]
    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub fn names(self) -> Vec<&'static str> {
        Self::NAMES.into_iter().filter(|n| self.has(n)).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Fast,
    Normal,
    Maximum,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub parts: Parts,
    pub cutting: Cutting,
    /// Average length of a deduplication segment, a power of two.
    pub chunk: usize,
    /// Largest literal leaf.
    pub block: usize,
    /// Largest video leaf.
    pub segment: usize,
    /// How many finalists are coded in full before one is chosen.
    pub finalists: usize,
    pub threads: usize,
    /// After this moment the remaining leaves get the fastest treatment. The archive stays exact,
    /// but its bytes then depend on the speed of the machine.
    pub deadline: Option<Instant>,
    /// The archive must be restorable at a fair speed with this much memory, or with the default if
    /// that is less.
    pub memory: u64,
}

impl Config {
    pub fn new(level: Level, threads: usize) -> Self {
        let off = |names: &[&str]| names.iter().filter_map(|n| Parts::named(n).ok()).fold(Parts::ALL, Parts::without);
        let (parts, chunk, block, segment, finalists) = match level {
            Level::Fast => (off(&["cm", "lzma", "brotli", "arith", "video"]), 16 << 10, 4 << 20, 16 << 20, 1),
            Level::Normal => (off(&["cm", "brotli"]), 8 << 10, 8 << 20, 16 << 20, 1),
            Level::Maximum => (Parts::ALL, 4 << 10, 64 << 20, 64 << 20, 3),
        };
        Self {
            parts,
            cutting: Cutting::FastCdc,
            chunk,
            block,
            segment,
            finalists,
            threads,
            deadline: None,
            memory: Limits::default().memory,
        }
    }

    /// These settings, or the fastest ones once the deadline has passed.
    pub(crate) fn now(&self) -> Self {
        if self.deadline.is_some_and(|d| Instant::now() > d) {
            Self { parts: Self::new(Level::Fast, 1).parts, ..*self }
        } else {
            *self
        }
    }

    /// Rejects values the engine cannot work with.
    pub fn check(&self) -> Result<()> {
        let fine = self.chunk.is_power_of_two()
            && (64..=1 << 20).contains(&self.chunk)
            && (1 << 10..=256 << 20).contains(&self.block)
            && (1 << 16..=1 << 30).contains(&self.segment)
            && self.block >= self.chunk * 4;
        if fine { Ok(()) } else { Err(Error::Unsupported("segment or block size out of range".into())) }
    }
}

/// What the archive is made of: per leaf kind or codec, the count, original bytes and stored bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub kinds: BTreeMap<String, [u64; 3]>,
    pub codecs: BTreeMap<String, [u64; 3]>,
    pub graph: u64,
    pub pieces: u64,
    pub rules: u64,
    /// Bytes of segments seen before, in this file or in the reference database.
    pub duplicate: u64,
    pub chunks: u64,
    pub unique_chunks: u64,
    pub external: u64,
    pub total: u64,
}
