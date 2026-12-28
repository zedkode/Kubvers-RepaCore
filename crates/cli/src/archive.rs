//! Compress, decompress and inspect, for both engines.

use crate::progress::Progress;
use crate::resources::Resources;
use crate::{ClassicArgs, CompressArgs, Database, Engine, Mode};
use anyhow::{Context, Result, bail, ensure};
use repacore_core::io::{AtomicFile, Mapped, hex};
use repacore_core::krc::{Archive, Engine as KrcEngine};
use repacore_core::{Error, Limits};
use repacore_experimental::{Shared, Stats, Store};
use repacore_reference::RepaBase;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

fn classic_params(data: &[u8], a: &ClassicArgs, memory: u64) -> repacore_classic::Params {
    let mut p = match a.image {
        Some((w, h, skip)) => repacore_classic::Params::image(w, h, a.symbol_bits.unwrap_or(24), a.strip_blocks, skip),
        None => {
            let mut p = repacore_classic::detect(data);
            if let Some(b) = a.symbol_bits {
                p = repacore_classic::Params { symbol_bits: b, ..Default::default() };
            }
            p.strip_blocks = a.strip_blocks.unwrap_or(p.strip_blocks);
            p
        }
    };
    p.offset_frames = a.offset_frames;
    // About 48 bytes of index and references per distinct block.
    p.max_index = (memory / 48) as usize;
    p
}

fn limits(res: &Resources) -> Limits {
    Limits { memory: res.memory_limit, ..Limits::default() }
}

pub fn compress(a: &CompressArgs) -> Result<()> {
    let input = Mapped::open(&a.input).with_context(|| format!("cannot open {}", a.input.display()))?;
    let output = a.output.clone().unwrap_or_else(|| {
        let mut n = a.input.clone().into_os_string();
        n.push(".krc");
        n.into()
    });
    let start = Instant::now();
    let bar = Progress::new(input.len() as u64);
    let mut out = AtomicFile::create(&output, a.force)?;
    let mut added = 0;
    let archive = match a.engine {
        Engine::Classic => {
            ensure!(a.mode == Mode::Standalone, "the classic engine has no shared mode");
            let p = classic_params(&input, &a.classic, a.res.memory_limit);
            let (_, st) = repacore_classic::compress(&input, &p, a.res.throttle(out.writer()), &mut |done, st| {
                bar.show(done, 0, "classic", st.blocks - st.unique_blocks, st.unique_blocks);
            })?;
            println!(
                "blocks {} (unique {}), strips {} (unique {}), frames {} (unique {}, offset {})",
                st.blocks, st.unique_blocks, st.strips, st.unique_strips, st.frames, st.unique_frames, st.offset_frames
            );
            println!(
                "bytes: alphabet {}, blocks {}, strips {}, frames {}, program {}, literal {}",
                st.alphabet_bytes, st.block_bytes, st.strip_bytes, st.frame_bytes, st.program_bytes, st.literal_bytes
            );
            st.archive
        }
        Engine::Experimental => {
            let cfg = a.experimental.config(&a.res);
            bar.message("analysing");
            let base = match (&a.base, a.mode) {
                (Some(dir), Mode::Shared) => Some(RepaBase::open(dir, limits(&a.res))?),
                _ => None,
            };
            let mut addition = base.as_ref().map(RepaBase::add).transpose()?;
            let shared =
                base.as_ref().map(|b| Shared { base: b, store: addition.as_mut().map(|s| s as &mut dyn Store) });
            let tick = |t: &repacore_experimental::Tick| {
                bar.show(t.done, t.stored, t.algorithm, t.chunks - t.unique_chunks, t.unique_chunks);
            };
            let (_, st) = repacore_experimental::compress(&input, &cfg, shared, a.res.throttle(out.writer()), &tick)?;
            describe(&st);
            // The database first: an archive must never exist without the data it needs.
            if let Some(s) = addition {
                added = s.commit()?;
            }
            st.total
        }
    };
    bar.finish();
    let secs = start.elapsed().as_secs_f64();
    let mut checked = String::new();
    if a.verify || !a.no_verify {
        // Before the archive gets its name, and so before it can replace an older one.
        let t = Instant::now();
        let mut same = Comparing { original: &input, at: 0, difference: None };
        let result = restore(out.written()?, a.base.as_deref(), &a.res, &mut same, &mut |_| {});
        let difference = same.difference.or((same.at != input.len()).then_some(same.at));
        if difference.is_some() || result.is_err() {
            let name = |n| crate::PathBuf::from(format!("{}.failed{n}", output.display()));
            let kept = (1..).map(name).find(|p| !p.exists()).context("no free name")?;
            out.keep_as(&kept)?;
            bail!(
                "verification FAILED, first difference at byte {difference:?}, {result:?}; the bad archive is kept as {}",
                kept.display()
            );
        }
        checked = format!("verified byte by byte and by SHA-256 in {:.2} s", t.elapsed().as_secs_f64());
    }
    out.commit()?;
    println!(
        "{} -> {} bytes ({}) in {secs:.2} s, {:.1} MB/s",
        input.len(),
        archive,
        ratio(input.len() as u64, archive),
        input.len() as f64 / 1e6 / secs.max(1e-9)
    );
    if a.mode == Mode::Shared {
        println!(
            "the reference database grew by {added} bytes; archive and growth together: {}",
            ratio(input.len() as u64, archive + added)
        );
    }
    println!("{checked}");
    Ok(())
}

/// Compares what is written to it with the original.
struct Comparing<'a> {
    original: &'a [u8],
    at: usize,
    difference: Option<usize>,
}

impl Write for Comparing<'_> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let want = &self.original[self.at.min(self.original.len())..];
        if self.difference.is_none() && want.get(..b.len()) != Some(b) {
            self.difference = Some(self.at + b.iter().zip(want).take_while(|(a, b)| a == b).count());
        }
        self.at += b.len();
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn describe(st: &Stats) {
    println!(
        "segments {} (unique {}), repeated bytes {}, pieces {}, grammar rules {}",
        st.chunks, st.unique_chunks, st.duplicate, st.pieces, st.rules
    );
    let width = st.codecs.keys().chain(st.kinds.keys()).map(String::len).max().unwrap_or(0);
    for (name, [n, original, stored]) in st.kinds.iter().chain(&st.codecs) {
        println!("  {name:width$}  {n:>7} leaves {original:>14} -> {stored:>13} bytes");
    }
    println!("  {:width$}  {:>7}        {:>14}    {:>13} bytes", "graph", "", "", st.graph);
}

pub fn ratio(original: u64, total: u64) -> String {
    if original == 0 {
        return "empty input".into();
    }
    format!(
        "ratio {:.4}, saving {:.3}%",
        original as f64 / total as f64,
        (1.0 - total as f64 / original as f64) * 100.0
    )
}

fn restore(
    input: &Path,
    base: Option<&Path>,
    res: &Resources,
    out: &mut dyn Write,
    tell: &mut dyn FnMut(u64),
) -> Result<()> {
    let data = Mapped::open(input).with_context(|| format!("cannot open {}", input.display()))?;
    let lim = limits(res);
    let a = Archive::parse(&data, &lim)?;
    match a.header.engine {
        KrcEngine::Classic => repacore_classic::decompress(&a, &lim, out, &mut |done| tell(done))?,
        KrcEngine::Experimental => {
            let base = base.map(|b| RepaBase::open(b, lim)).transpose()?;
            let fetch = |sha: &[u8; 32]| match &base {
                Some(b) => b.leaf(sha),
                None => Err(Error::Unsupported("this archive needs its reference database (--base DIR)".into())),
            };
            let mut done = 0;
            repacore_experimental::decompress(&a, &fetch, &lim, res.threads(), out, &mut |n| {
                done += n;
                tell(done);
            })?;
        }
    }
    Ok(())
}

/// Bytes that this user may still write to the file system of `file`.
fn free_space(file: &Path) -> Result<u64> {
    let dir = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let path = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes())?;
    // SAFETY: statvfs is plain data, `path` ends in a zero byte, and the call only writes to `s`.
    let (mut s, r): (libc::statvfs, _);
    unsafe {
        s = std::mem::zeroed();
        r = libc::statvfs(path.as_ptr(), &mut s);
    }
    ensure!(r == 0, "cannot examine {}: {}", dir.display(), std::io::Error::last_os_error());
    Ok(s.f_bavail * s.f_frsize)
}

pub fn decompress(input: &Path, output: &Path, force: bool, base: Option<&Path>, res: &Resources) -> Result<()> {
    let size = Archive::parse(&Mapped::open(input)?, &limits(res))?.header.original_size;
    let bar = Progress::new(size);
    let mut tell = |done| bar.show(done, 0, "decoding", 0, 0);
    if output == Path::new("-") {
        let mut out = res.throttle(std::io::stdout().lock());
        restore(input, base, res, &mut out, &mut tell)?;
        out.flush()?;
    } else {
        // A small archive may stand for any amount of data; find out before the disk is full.
        let free = free_space(output)?;
        ensure!(size <= free, "restoring needs {size} bytes, but only {free} are free at {}", output.display());
        let mut file = AtomicFile::create(output, force)?;
        restore(input, base, res, &mut res.throttle(file.writer()), &mut tell)?;
        file.commit()?;
    }
    bar.finish();
    Ok(())
}

pub fn inspect(input: &Path) -> Result<()> {
    let data = Mapped::open(input)?;
    let lim = Limits::default();
    let a = Archive::parse(&data, &lim)?;
    let h = &a.header;
    println!("KRC1, engine {:?} v{}, mode {:?}, flags {:#x}", h.engine, h.engine_version, h.mode, h.flags);
    println!(
        "original {} bytes, archive {} bytes, {}",
        h.original_size,
        a.total_len,
        ratio(h.original_size, a.total_len)
    );
    println!("sha256 {}", hex(&h.sha256));
    if h.engine == KrcEngine::Classic {
        for s in &a.sections {
            println!("  section {:>3}: {} bytes", s.tag, s.payload.len());
        }
        let i = repacore_classic::inspect(&a, &lim)?;
        println!(
            "symbols {} of {} bits ({}-bit addresses), strip {} blocks, frame {} strips, image {:?}",
            i.symbols,
            i.params.symbol_bits,
            i.address_bits,
            i.params.strip_blocks,
            i.params.frame_strips,
            i.params.image
        );
        println!("unique blocks {}, strips {}, frames {}", i.unique_blocks, i.unique_strips, i.unique_frames);
    } else {
        let i = repacore_experimental::inspect(&a, &lim)?;
        for (kind, [n, original, stored]) in &i.kinds {
            println!("  {kind:10} {n:>7} leaves {original:>14} -> {stored:>13} bytes");
        }
        println!("  {:10} {:>7} atoms, {} rules, {} symbols, {} bytes", "graph", i.atoms, i.rules, i.symbols, i.graph);
        for sha in &i.external {
            println!("  needs leaf {} of a reference database", hex(sha));
        }
    }
    Ok(())
}

pub fn database(d: &Database) -> Result<()> {
    let open = |dir: &Path| -> Result<RepaBase> {
        ensure!(dir.join("packs").is_dir(), "{} is not a reference database", dir.display());
        Ok(RepaBase::open(dir, Limits::default())?)
    };
    match d {
        Database::Stats { dir } => {
            let b = open(dir)?;
            b.damaged().iter().for_each(|d| println!("DAMAGED: {d}"));
            let t = b.totals();
            println!("packs {}, leaves {}, segments {}", t.packs, t.leaves, t.segments);
            println!(
                "holds {} bytes of data in {} bytes ({}), of which index {}",
                t.original,
                t.stored,
                ratio(t.original, t.stored.max(1)),
                t.index
            );
        }
        Database::Verify { dir } => {
            let b = open(dir)?;
            let bad = b.verify();
            bad.iter().for_each(|b| println!("FAILED: {b}"));
            ensure!(bad.is_empty(), "{} parts of the reference database are damaged", bad.len());
            println!("all {} leaves are intact", b.totals().leaves);
        }
        Database::Export { archive, base, output, force } => {
            let b = open(base)?;
            let data = Mapped::open(archive)?;
            let a = Archive::parse(&data, &Limits::default())?;
            ensure!(a.header.engine == KrcEngine::Experimental, "only experimental archives use a reference database");
            let mut out = AtomicFile::create(output, *force)?;
            let (_, size) =
                repacore_experimental::embed(&a, &|sha| b.leaf(sha).and_then(|_| b.coded(sha)), out.writer())?;
            out.commit()?;
            println!("{} -> {size} bytes, standalone", a.total_len);
        }
    }
    Ok(())
}
