//! Describes a file without compressing it.

use anyhow::Result;
use repacore_core::io::Mapped;
use repacore_core::key::{KeyIndex, hash64};
use repacore_dag::chunk::{Cutting, next};
use std::path::Path;

pub fn run(input: &Path, gpu: bool, threads: usize) -> Result<()> {
    let d = Mapped::open(input)?;
    println!("{} bytes", d.len());
    if d.is_empty() {
        return Ok(());
    }
    println!(
        "entropy: {:.4} bits per byte alone, {:.4} given the byte before",
        repacore_entropy::entropy(&d),
        order1(&d)
    );
    // The first 256 MB answer the question; the engine itself looks at everything.
    let part = &d[..d.len().min(256 << 20)];
    if part.len() < d.len() {
        println!("the searches below look at the first {} bytes", part.len());
    }
    for (name, how, size) in [
        ("fixed 4 KiB", Cutting::Fixed, 4 << 10),
        ("content-defined, 1 KiB on average", Cutting::FastCdc, 1 << 10),
        ("content-defined, 8 KiB on average", Cutting::FastCdc, 8 << 10),
        ("content-defined, 64 KiB on average", Cutting::FastCdc, 64 << 10),
    ] {
        let (segments, repeated, bytes) = repeats(part, how, size);
        println!(
            "segments, {name}: {segments}, of which {repeated} repeat earlier ones ({bytes} bytes, {:.3} %)",
            bytes as f64 / part.len() as f64 * 100.0
        );
    }
    let blocks = part.len().div_ceil(64 << 10);
    let exact = |b: &[u8]| repacore_math::find(b).is_some_and(|f| f.1 == b.len());
    let generated = part.chunks(64 << 10).filter(|b| exact(b)).count();
    println!("64 KiB blocks that a small generator reproduces: {generated} of {blocks}");
    let part = &d[..d.len().min(16 << 20) / repacore_gpu::SEARCHED * repacore_gpu::SEARCHED];
    if !part.is_empty() {
        let start = std::time::Instant::now();
        let (counts, by) =
            if gpu { on_gpu(part)? } else { (repacore_gpu::search_cpu(part, threads), "processor".into()) };
        if let Some((period, n)) = repacore_gpu::best_period(&counts) {
            println!(
                "best distance up to {}: {period} bytes, where {:.2} % of the bytes repeat ({by}, {:.2} s)",
                repacore_gpu::LAGS,
                n as f64 / part.len() as f64 * 100.0,
                start.elapsed().as_secs_f64()
            );
        }
    }
    movie(&d);
    Ok(())
}

#[cfg(feature = "gpu")]
fn on_gpu(d: &[u8]) -> Result<(Vec<u32>, String)> {
    let g = repacore_gpu::Gpu::new()?;
    Ok((g.search(d)?.0, g.name))
}

#[cfg(not(feature = "gpu"))]
fn on_gpu(_: &[u8]) -> Result<(Vec<u32>, String)> {
    anyhow::bail!("this build has no GPU support; build with --features gpu")
}

fn order1(d: &[u8]) -> f64 {
    let mut counts = vec![0u64; 1 << 16];
    d.windows(2).for_each(|w| counts[usize::from(w[0]) << 8 | usize::from(w[1])] += 1);
    let bits: f64 = counts
        .chunks(256)
        .map(|row| {
            let n = row.iter().sum::<u64>() as f64;
            row.iter().filter(|&&c| c > 0).map(|&c| c as f64 * (n / c as f64).log2()).sum::<f64>()
        })
        .sum();
    bits / d.len() as f64
}

/// Segments, repeated segments, and bytes in repeated segments.
fn repeats(d: &[u8], how: Cutting, size: usize) -> (usize, usize, usize) {
    let mut index = KeyIndex::new(1 << 24);
    let (mut places, mut at, mut repeated, mut bytes, mut all) = (Vec::new(), 0, 0, 0, 0);
    while at < d.len() {
        let s = &d[at..at + next(&d[at..], size, how)];
        let same = |i: u32| places.get(i as usize).is_some_and(|&(p, n): &(usize, usize)| d[p..p + n] == *s);
        if index.intern(hash64(s), same).1 {
            places.push((at, s.len()));
        } else {
            repeated += 1;
            bytes += s.len();
        }
        all += 1;
        at += s.len();
    }
    (all, repeated, bytes)
}

fn movie(d: &[u8]) {
    let m = repacore_mp4::parse(d);
    if m.tracks.is_empty() {
        return;
    }
    println!("MP4, {} atoms{}", m.atoms.len(), if m.fragmented { ", fragmented" } else { "" });
    let mut inside = 0;
    for t in &m.tracks {
        let bytes: usize = t.samples.iter().map(|s| s.len).sum();
        inside += bytes;
        let secs = t.duration as f64 / f64::from(t.timescale.max(1));
        println!(
            "  track {} {} {}x{}: {} samples, {bytes} bytes, {secs:.2} s, {:.0} kbit/s, {} key frames",
            t.id,
            String::from_utf8_lossy(&t.codec),
            t.width,
            t.height,
            t.samples.len(),
            bytes as f64 * 8.0 / 1000.0 / secs.max(1e-9),
            t.key_frames.unwrap_or(t.samples.len())
        );
        if t.codec.starts_with(b"avc") {
            nal_types(d, t);
        }
    }
    println!("  outside of samples: {} bytes", d.len().saturating_sub(inside));
}

fn nal_types(d: &[u8], t: &repacore_mp4::Track) {
    const NAMES: [(u8, &str); 6] =
        [(1, "slice"), (5, "IDR slice"), (6, "SEI"), (7, "SPS"), (8, "PPS"), (9, "delimiter")];
    let mut sums = std::collections::BTreeMap::<u8, (usize, usize)>::new();
    for (at, len) in t.nals(d) {
        if len > 0 && at < d.len() {
            let e = sums.entry(d[at] & 31).or_default();
            *e = (e.0 + 1, e.1 + len);
        }
    }
    for (kind, (n, bytes)) in sums {
        let name = NAMES.iter().find(|x| x.0 == kind).map_or("other", |x| x.1);
        println!("    NAL {kind} {name}: {n}, {bytes} bytes");
    }
}
