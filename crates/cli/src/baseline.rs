//! Established compressors, run in their own process so memory and time are measured alike.

use anyhow::{Context, Result, bail};
use std::fs::File;
use std::io::{BufReader, BufWriter, Write, copy};
use std::path::Path;

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum Direction {
    C,
    D,
}

/// `algorithm` is `name` or `name:level`: raw, zstd, lzma, brotli, lz4.
pub fn run(algorithm: &str, direction: Direction, input: &Path, output: &Path) -> Result<()> {
    let (name, level) = algorithm.split_once(':').unwrap_or((algorithm, ""));
    let level = |default: u32| if level.is_empty() { Ok(default) } else { level.parse::<u32>().context("level") };
    let mut r = BufReader::with_capacity(1 << 20, File::open(input)?);
    let sink: Box<dyn Write> =
        if output == Path::new("-") { Box::new(std::io::stdout()) } else { Box::new(File::create_new(output)?) };
    let mut w = BufWriter::with_capacity(1 << 20, sink);
    match (name, direction) {
        ("raw", _) => {
            copy(&mut r, &mut w)?;
        }
        ("zstd", Direction::C) => {
            let mut e = zstd::Encoder::new(&mut w, level(19)? as i32)?;
            e.long_distance_matching(true)?;
            e.window_log(27)?;
            copy(&mut r, &mut e)?;
            e.finish()?;
        }
        ("zstd", Direction::D) => {
            let mut d = zstd::Decoder::new(&mut r)?;
            d.window_log_max(27)?;
            copy(&mut d, &mut w)?;
        }
        ("lzma", Direction::C) => {
            let mut e = liblzma::write::XzEncoder::new(&mut w, level(6)?);
            copy(&mut r, &mut e)?;
            e.finish()?;
        }
        ("lzma", Direction::D) => {
            copy(&mut liblzma::read::XzDecoder::new(&mut r), &mut w)?;
        }
        ("brotli", Direction::C) => {
            let mut e = brotli::CompressorReader::new(&mut r, 1 << 20, level(9)?, 24);
            copy(&mut e, &mut w)?;
        }
        ("brotli", Direction::D) => {
            copy(&mut brotli::Decompressor::new(&mut r, 1 << 20), &mut w)?;
        }
        ("lz4", Direction::C) => {
            let mut e = lz4_flex::frame::FrameEncoder::new(&mut w);
            copy(&mut r, &mut e)?;
            e.finish()?;
        }
        ("lz4", Direction::D) => {
            copy(&mut lz4_flex::frame::FrameDecoder::new(&mut r), &mut w)?;
        }
        _ => bail!("unknown algorithm {name}"),
    }
    w.flush()?;
    Ok(())
}
