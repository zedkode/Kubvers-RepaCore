//! RepaCore Research Lab: a controlled search for better engine settings.
//!
//! One part of the data steers the search, another only judges the result, so that settings that
//! merely fit the first part are seen for what they are. Every trial is restored and compared, and
//! every trial is recorded, the failed ones too. The lab changes settings, never source code.

use crate::resources::Resources;
use anyhow::{Context, Result, ensure};
use repacore_core::io::Mapped;
use repacore_core::krc::Archive;
use repacore_core::{Error, Limits};
use repacore_dag::chunk::Cutting;
use repacore_experimental::{Config, Level, Parts, compress, decompress};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Largest amount of data per set: the archives of a trial live in memory.
const MOST: usize = 256 << 20;

struct Outcome {
    size: u64,
    secs: f64,
}

fn trial(sets: &[Vec<u8>], cfg: &Config) -> Result<Outcome> {
    let start = Instant::now();
    let mut size = 0;
    for d in sets {
        let (krc, _) = compress(d, cfg, None, Cursor::new(Vec::new()), &|_| {})?;
        let krc = krc.into_inner();
        size += krc.len() as u64;
        let mut back = Vec::with_capacity(d.len());
        let lim = Limits::default();
        let none = |_: &[u8; 32]| Err(Error::Unsupported("no database".into()));
        decompress(&Archive::parse(&krc, &lim)?, &none, &lim, cfg.threads, &mut back, &mut |_| {})?;
        ensure!(back == *d, "the restored data differs");
    }
    Ok(Outcome { size, secs: start.elapsed().as_secs_f64() })
}

fn describe(c: &Config) -> String {
    format!(
        "chunk={} block={} segment={} cutting={:?} finalists={} parts={}",
        c.chunk,
        c.block,
        c.segment,
        c.cutting,
        c.finalists,
        c.parts.names().join("+")
    )
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n
    }
}

/// Changes one or two settings.
fn vary(c: &Config, r: &mut Rng) -> Config {
    let mut n = *c;
    for _ in 0..=r.below(2) {
        match r.below(7) {
            0 | 1 => n.chunk = 256 << r.below(9),
            2 | 3 => n.block = (256 << 10) << r.below(9),
            4 => n.finalists = 1 + r.below(4),
            5 => n.cutting = if n.cutting == Cutting::Fixed { Cutting::FastCdc } else { Cutting::Fixed },
            _ => {
                if let Ok(p) = Parts::named(Parts::NAMES[r.below(Parts::NAMES.len())]) {
                    n.parts = if n.parts.without(p) == n.parts { n.parts.with(p) } else { n.parts.without(p) };
                }
            }
        }
    }
    n
}

pub fn run(
    input: &Path,
    validation: &[PathBuf],
    iterations: u32,
    budget: Duration,
    seed: u64,
    json: Option<&Path>,
    res: &Resources,
) -> Result<()> {
    let start = Instant::now();
    let d = Mapped::open(input)?;
    let (search, judge) = if validation.is_empty() {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for (i, c) in d[..d.len().min(MOST * 2)].chunks(1 << 20).enumerate() {
            if i % 2 == 0 { a.extend(c) } else { b.extend(c) }
        }
        ensure!(!b.is_empty(), "the file is too small to hold back a part; pass --validation");
        (vec![a], vec![b])
    } else {
        ensure!(d.len() <= MOST, "the file is larger than {MOST} bytes");
        let judge = validation.iter().map(|p| Ok(Mapped::open(p)?.to_vec())).collect::<Result<Vec<_>>>()?;
        (vec![d.to_vec()], judge)
    };
    let mut log = json
        .map(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).with_context(|| p.display().to_string()))
        .transpose()?;
    let mut note = |set: &str, n: u32, c: &Config, r: &Result<Outcome>, better: bool| -> Result<()> {
        let (size, secs, error) = match r {
            Ok(o) => (Some(o.size), Some(o.secs), None),
            Err(e) => (None, None, Some(e.to_string())),
        };
        let line = serde_json::json!({
            "file": input.file_name().map(|n| n.to_string_lossy()), "seed": seed, "set": set, "trial": n,
            "settings": describe(c), "size": size, "seconds": secs, "identical": r.is_ok(), "error": error, "better": better,
        });
        if let Some(f) = &mut log {
            writeln!(f, "{line}")?;
        }
        println!(
            "{set:12} {n:>3} {} {:>12} {:>8} {}",
            if better { "*" } else { " " },
            size.map_or("FAILED".into(), |s| s.to_string()),
            secs.map_or(String::new(), |s| format!("{s:.1} s")),
            describe(c)
        );
        Ok(())
    };
    let first = Config::new(Level::Normal, res.threads());
    let r = trial(&search, &first);
    note("search", 0, &first, &r, true)?;
    let (mut best, mut size) = (first, r?.size);
    let mut rng = Rng(seed | 1);
    let mut failed = 0;
    for n in 1..=iterations {
        if start.elapsed() > budget {
            println!("time budget used up after {} trials", n - 1);
            break;
        }
        let c = vary(&best, &mut rng);
        if c == best || c.check().is_err() {
            continue;
        }
        let r = trial(&search, &c);
        failed += u32::from(r.is_err());
        let better = r.as_ref().is_ok_and(|o| o.size < size);
        note("search", n, &c, &r, better)?;
        if let Some(o) = r.ok().filter(|_| better) {
            (best, size) = (c, o.size);
        }
    }
    let (a, b) = (trial(&judge, &first), trial(&judge, &best));
    note("validation", 0, &first, &a, false)?;
    note("validation", 1, &best, &b, false)?;
    let (a, b) = (a?, b?);
    println!(
        "on data the search never saw: {} -> {} bytes ({:+.3} %), {:.1} s -> {:.1} s",
        a.size,
        b.size,
        (b.size as f64 / a.size as f64 - 1.0) * 100.0,
        a.secs,
        b.secs
    );
    ensure!(failed == 0, "{failed} trials did not restore the data");
    Ok(())
}
