//! RepaCore Classic: the storage hierarchy of patent NL1009908C2, without any modern coding.
//!
//! Numbers in comments are the reference numerals of Fig. 3. Every level stores a distinct content
//! once, numbers it in order of first appearance and afterwards stores only the reference.
//! Interpretations of undocumented parts are listed in docs/research/reconstruction-hypotheses.md.

mod decode;
mod encode;
mod source;

pub use decode::{Info, decompress, inspect};
pub use encode::{Stats, compress};
pub use source::detect;

/// Elements per block: 16 x 16 pixels, or 256 consecutive symbols in the one-dimensional mode.
pub const BLOCK: usize = 256;
pub const SIDE: usize = 16;

pub(crate) mod tag {
    pub const PARAMS: u8 = 1;
    pub const ALPHABET: u8 = 2;
    pub const BLOCKS: u8 = 3;
    pub const STRIPS: u8 = 4;
    pub const FRAMES: u8 = 5;
    pub const PROGRAM: u8 = 6;
    pub const PROLOGUE: u8 = 7;
    pub const EPILOGUE: u8 = 8;
}

pub(crate) const FLAG_OFFSET_FRAMES: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Bytes before the first pixel, stored verbatim.
    pub header: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Params {
    /// Width of an elementary value (memory 30): 1, 4, 8, 16, 24 or 32 bits.
    pub symbol_bits: u32,
    /// Blocks per strip: 64 in the patent, 61 for the unpadded 976-pixel line.
    pub strip_blocks: u32,
    /// Strips per frame: 40 in the patent.
    pub frame_strips: u32,
    pub image: Option<Image>,
    /// "2 = 1 - 20" of NL1005930C2: a frame equal to an earlier one plus a constant. That rule is
    /// not in NL1009908C2, so it is off by default.
    pub offset_frames: bool,
    /// Entries per dictionary that stay searchable; bounds memory on huge inputs.
    pub max_index: usize,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            symbol_bits: 8,
            strip_blocks: 64,
            frame_strips: 40,
            image: None,
            offset_frames: false,
            max_index: usize::MAX,
        }
    }
}

impl Params {
    /// Image geometry with `strip_blocks` blocks per strip; the line is padded when they are wider.
    pub fn image(width: u32, height: u32, symbol_bits: u32, strip_blocks: Option<u32>, header: u64) -> Self {
        Self {
            symbol_bits,
            strip_blocks: strip_blocks.unwrap_or(width.div_ceil(SIDE as u32)),
            frame_strips: height.div_ceil(SIDE as u32),
            image: Some(Image { width, height, header }),
            ..Self::default()
        }
    }

    pub(crate) fn validate(&self) -> repacore_core::Result<()> {
        let bad = |m: &str| Err(repacore_core::Error::Unsupported(m.into()));
        if ![1, 4, 8, 16, 24, 32].contains(&self.symbol_bits) {
            return bad("symbol width must be 1, 4, 8, 16, 24 or 32 bits");
        }
        if self.strip_blocks == 0 || self.frame_strips == 0 {
            return bad("empty strips or frames");
        }
        if u64::from(self.strip_blocks) * u64::from(self.frame_strips) > 1 << 22 {
            return bad("frame larger than 2^30 symbols");
        }
        if let Some(i) = self.image {
            let side = SIDE as u64;
            if self.symbol_bits < 8 || i.width == 0 || i.height == 0 {
                return bad("image geometry needs whole-byte pixels and a non-empty size");
            }
            if u64::from(i.width) > u64::from(self.strip_blocks) * side
                || u64::from(i.height) > u64::from(self.frame_strips) * side
            {
                return bad("image does not fit in its strips");
            }
        }
        Ok(())
    }

    pub(crate) fn frame_blocks(&self) -> usize {
        self.strip_blocks as usize * self.frame_strips as usize
    }

    /// Real (unpadded) symbols in a full frame.
    pub(crate) fn frame_symbols(&self) -> u64 {
        match self.image {
            Some(i) => u64::from(i.width) * u64::from(i.height),
            None => (self.frame_blocks() * BLOCK) as u64,
        }
    }
}
