//! Benchmark: every method runs in its own process. The decoder writes to a pipe and never learns
//! the path of the original, so a match also proves that the archive is self-contained.

use crate::resources::Resources;
use anyhow::{Context, Result, ensure};
use repacore_core::Limits;
use repacore_core::io::{Hasher, Mapped, sha256};
use repacore_core::krc::Archive;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Row {
    pub file: String,
    pub kind: String,
    pub method: String,
    pub original: u64,
    /// Everything the decoder needs: archive plus external dependencies.
    pub total: u64,
    pub compress_s: f64,
    pub compress_spread_s: f64,
    pub decompress_s: f64,
    pub compress_cpu: f64,
    pub decompress_cpu: f64,
    pub compress_rss: u64,
    pub decompress_rss: u64,
    pub repeats: u32,
    pub identical: bool,
    pub sha256_ok: bool,
    /// First differing byte, or the error that stopped the run.
    pub note: String,
    /// Where the bytes of an Experimental archive go: leaves, original bytes, stored bytes.
    #[serde(default)]
    pub parts: BTreeMap<String, [u64; 3]>,
}

/// What `--all-engines` compares.
pub const ALL: [&str; 9] = [
    "raw",
    "lz4",
    "zstd:19",
    "lzma:6",
    "brotli:9",
    "classic",
    "experimental:fast",
    "experimental:normal",
    "experimental:maximum",
];

struct Usage {
    wall: f64,
    cpu: f64,
    rss: u64,
    ok: bool,
}

/// Waits for `child` and returns its own resource usage.
fn wait(child: std::process::Child, start: Instant) -> Result<Usage> {
    let mut status = 0;
    // SAFETY: rusage is plain data; wait4 only writes to the two locals and `child` is ours.
    let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
    let r = unsafe { libc::wait4(child.id() as i32, &mut status, 0, &mut ru) };
    ensure!(r > 0, "wait4 failed: {}", std::io::Error::last_os_error());
    let secs = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    Ok(Usage {
        wall: start.elapsed().as_secs_f64(),
        cpu: secs(ru.ru_utime) + secs(ru.ru_stime),
        rss: ru.ru_maxrss as u64 * 1024,
        ok: status == 0,
    })
}

/// `classic`, `experimental[:level[:part+part]]` with parts to switch off, or a reference codec such as `zstd:19`.
fn commands(method: &str, input: &Path, archive: &Path, threads: usize) -> Result<(Command, Command)> {
    let exe = std::env::current_exe()?;
    let (mut c, mut d) = (Command::new(&exe), Command::new(&exe));
    let (name, option) = method.split_once(':').unwrap_or((method, ""));
    if matches!(name, "classic" | "experimental") {
        c.args(["compress", "--no-verify", "--engine", name, "--threads", &threads.to_string(), "--output"])
            .arg(archive)
            .arg(input);
        let (level, off) = option.split_once(':').unwrap_or((option, ""));
        if !level.is_empty() {
            c.args(["--level", level]);
        }
        if !off.is_empty() {
            c.args(["--disable", &off.replace('+', ",")]);
        }
        d.args(["decompress", "--threads", &threads.to_string(), "--output", "-"]).arg(archive);
    } else {
        c.args(["codec", method, "c"]).arg(input).arg(archive);
        d.args(["codec", method, "d"]).arg(archive).arg("-");
    }
    Ok((c, d))
}

pub fn run(input: &Path, kind: &str, method: &str, repeats: u32, threads: usize, work: &Path) -> Result<Row> {
    let original = Mapped::open(input)?;
    let archive: PathBuf = work.join(format!("bench-{}-{}.tmp", std::process::id(), method.replace(':', "-")));
    let mut row = Row {
        file: input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        kind: kind.into(),
        method: method.into(),
        original: original.len() as u64,
        total: 0,
        compress_s: 0.0,
        compress_spread_s: 0.0,
        decompress_s: 0.0,
        compress_cpu: 0.0,
        decompress_cpu: 0.0,
        compress_rss: 0,
        decompress_rss: 0,
        repeats,
        identical: false,
        sha256_ok: false,
        note: String::new(),
        parts: BTreeMap::new(),
    };
    let (mut ct, mut dt) = (Vec::new(), Vec::new());
    for _ in 0..repeats {
        let _ = std::fs::remove_file(&archive);
        let (mut c, mut d) = commands(method, input, &archive, threads)?;
        let start = Instant::now();
        let u = wait(c.stdout(Stdio::null()).stderr(Stdio::inherit()).spawn()?, start)?;
        if !u.ok {
            row.note = "compression failed".into();
            break;
        }
        ct.push(u.wall);
        row.compress_cpu = u.cpu / u.wall.max(1e-9);
        row.compress_rss = row.compress_rss.max(u.rss);
        row.total = std::fs::metadata(&archive)?.len();
        if method.starts_with("experimental") {
            row.parts = parts(&archive)?;
        }

        let start = Instant::now();
        let mut child = d.stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn()?;
        let mut pipe = child.stdout.take().context("no pipe")?;
        let (mut at, mut diff, mut sha) = (0usize, None, Hasher::default());
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = pipe.read(&mut buf)?;
            if n == 0 {
                break;
            }
            sha.update(&buf[..n]);
            let same = original.get(at..at + n) == Some(&buf[..n]);
            if !same && diff.is_none() {
                diff = Some((0..n).find(|&i| original.get(at + i) != Some(&buf[i])).map_or(at, |i| at + i));
            }
            at += n;
        }
        let u = wait(child, start)?;
        dt.push(u.wall);
        row.decompress_cpu = u.cpu / u.wall.max(1e-9);
        row.decompress_rss = row.decompress_rss.max(u.rss);
        row.identical = u.ok && diff.is_none() && at == original.len();
        row.sha256_ok = u.ok && sha.finish() == sha256(&original);
        if !row.identical || !row.sha256_ok {
            row.note = format!("FAILED at byte {}", diff.unwrap_or(at));
            break;
        }
    }
    let _ = std::fs::remove_file(&archive);
    row.compress_s = median(&mut ct);
    row.compress_spread_s = ct.last().unwrap_or(&0.0) - ct.first().unwrap_or(&0.0);
    row.decompress_s = median(&mut dt);
    Ok(row)
}

fn parts(archive: &Path) -> Result<BTreeMap<String, [u64; 3]>> {
    let data = Mapped::open(archive)?;
    let lim = Limits::default();
    let a = Archive::parse(&data, &lim)?;
    let i = repacore_experimental::inspect(&a, &lim)?;
    let mut parts = i.kinds;
    parts.insert("graph".into(), [i.atoms as u64, 0, i.graph]);
    let known: u64 = parts.values().map(|p| p[2]).sum();
    parts.insert("container".into(), [a.sections.len() as u64, 0, data.len() as u64 - known]);
    Ok(parts)
}

/// Files of a directory that nobody has written to for ten minutes.
pub fn files(dir: &Path, recursive: bool, most: u64) -> Result<Vec<PathBuf>> {
    let (mut out, mut dirs) = (Vec::new(), vec![dir.to_path_buf()]);
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).with_context(|| format!("cannot read {}", d.display()))? {
            let e = e?;
            let (kind, meta) = (e.file_type()?, e.metadata()?);
            if kind.is_dir() && recursive {
                dirs.push(e.path());
            } else if kind.is_file() && meta.len() <= most {
                if meta.modified()?.elapsed().is_ok_and(|t| t.as_secs() > 600) {
                    out.push(e.path());
                } else {
                    eprintln!("skipped, changed in the last ten minutes: {}", e.path().display());
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

pub fn table(
    inputs: &[PathBuf],
    methods: &[String],
    kind: &str,
    repeat: u32,
    json: Option<&Path>,
    work: Option<PathBuf>,
    res: &Resources,
) -> Result<()> {
    let work = work.unwrap_or_else(std::env::temp_dir);
    let mut rows = Vec::new();
    for i in inputs {
        for m in methods {
            let row = run(i, kind, m, repeat.max(1), res.threads(), &work)?;
            if let Some(j) = json {
                append(std::slice::from_ref(&row), j)?;
            }
            rows.push(row);
        }
    }
    print!("{}", markdown(&rows));
    ensure!(rows.iter().all(|r| r.identical && r.sha256_ok), "at least one method did not restore the file exactly");
    Ok(())
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

pub fn append(rows: &[Row], path: &Path) -> Result<()> {
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    for r in rows {
        // One write per line keeps rows whole when several benchmarks append at once.
        f.write_all(format!("{}\n", serde_json::to_string(r)?).as_bytes())?;
    }
    Ok(())
}

pub fn read(path: &Path) -> Result<Vec<Row>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    text.lines().filter(|l| !l.is_empty()).map(|l| Ok(serde_json::from_str(l)?)).collect()
}

const HEAD: [&str; 14] = [
    "File",
    "Kind",
    "Method",
    "Original (B)",
    "Total needed (B)",
    "Ratio",
    "Saving %",
    "Compress s (± range)",
    "MB/s",
    "Decompress s",
    "MB/s",
    "RAM comp./decomp. MB",
    "CPU comp./decomp.",
    "Identical (bytes / SHA-256)",
];

pub fn markdown(rows: &[Row]) -> String {
    let mut s = format!("| {} |\n|{}\n", HEAD.join(" | "), "---|".repeat(HEAD.len()));
    for r in rows {
        let (ratio, saving) = if r.original == 0 || r.total == 0 {
            ("n/a".into(), "n/a".into())
        } else {
            let q = r.total as f64 / r.original as f64;
            (format!("{:.4}", 1.0 / q), format!("{:.3}", (1.0 - q) * 100.0))
        };
        let speed = |t: f64| if t > 0.0 { format!("{:.1}", r.original as f64 / 1e6 / t) } else { "n/a".into() };
        let yes = |b: bool| if b { "yes" } else { "**NO**" };
        s += &format!(
            "| {} | {} | {} | {} | {} | {ratio} | {saving} | {:.2} (±{:.2}) | {} | {:.2} | {} | {} / {} | {:.1} / {:.1} | {} / {}{} |\n",
            r.file,
            r.kind,
            r.method,
            r.original,
            r.total,
            r.compress_s,
            r.compress_spread_s,
            speed(r.compress_s),
            r.decompress_s,
            speed(r.decompress_s),
            r.compress_rss / 1_000_000,
            r.decompress_rss / 1_000_000,
            r.compress_cpu,
            r.decompress_cpu,
            yes(r.identical),
            yes(r.sha256_ok),
            if r.note.is_empty() { String::new() } else { format!(" ({})", r.note) },
        );
    }
    s
}

pub fn csv(rows: &[Row]) -> String {
    let mut s = String::from(
        "file,kind,method,original,total,compress_s,compress_spread_s,decompress_s,compress_cpu,decompress_cpu,compress_rss,decompress_rss,repeats,identical,sha256_ok,note\n",
    );
    for r in rows {
        s += &format!(
            "\"{}\",{},{},{},{},{:.4},{:.4},{:.4},{:.2},{:.2},{},{},{},{},{},\"{}\"\n",
            r.file.replace('"', "\"\""),
            r.kind,
            r.method,
            r.original,
            r.total,
            r.compress_s,
            r.compress_spread_s,
            r.decompress_s,
            r.compress_cpu,
            r.decompress_cpu,
            r.compress_rss,
            r.decompress_rss,
            r.repeats,
            r.identical,
            r.sha256_ok,
            r.note,
        );
    }
    s
}
