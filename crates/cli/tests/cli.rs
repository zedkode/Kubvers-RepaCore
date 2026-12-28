//! The program as a user runs it: every step is its own process, and the decoder never sees the
//! original.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("repacore-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
    fn file(&self, name: &str, d: &[u8]) -> PathBuf {
        std::fs::write(self.0.join(name), d).unwrap();
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_repacore")).args(args).output().unwrap()
}

fn good(args: &[&str]) -> String {
    let o = run(args);
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}

fn bad(args: &[&str]) -> String {
    let o = run(args);
    assert!(!o.status.success(), "{args:?} should fail");
    let e = String::from_utf8(o.stderr).unwrap();
    assert!(!e.contains("panicked"), "{e}");
    e
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn sample() -> Vec<u8> {
    let mut x = 9u32;
    let mut d = Vec::new();
    for i in 0..30_000u32 {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        d.extend(format!("{i} value={} ", x >> 26).bytes());
    }
    d.extend_from_within(5_000..90_000);
    d.extend((0..50_000u32).flat_map(|i| (i * 7).to_le_bytes()));
    d
}

#[test]
fn both_engines_restore_a_file_in_another_process() {
    let dir = Dir::new("engines");
    let input = dir.file("in", &sample());
    let hidden = dir.0.join("hidden");
    for args in [
        vec!["--engine", "classic"],
        vec!["--engine", "classic", "--symbol-bits", "4", "--offset-frames"],
        vec!["--engine", "experimental", "--level", "fast"],
        vec!["--engine", "experimental", "--level", "maximum", "--verify"],
        vec!["--disable", "dedup,math", "--chunk", "2K", "--block", "64K", "--fixed-segments"],
        vec!["--only", "rans", "--no-verify"],
        vec!["--max-runtime", "0s", "--threads", "1", "--memory-limit", "300M"],
    ] {
        let krc = dir.0.join("out.krc");
        let mut all = vec!["compress", s(&input), "--output", s(&krc), "--force"];
        all.extend(&args);
        good(&all);
        // The original is out of reach while the archive is decoded.
        std::fs::rename(&input, &hidden).unwrap();
        let back = dir.0.join("back");
        good(&["decompress", s(&krc), "--output", s(&back), "--force"]);
        assert_eq!(run(&["decompress", s(&krc), "--output", "-"]).stdout, std::fs::read(&hidden).unwrap());
        std::fs::rename(&hidden, &input).unwrap();
        assert!(good(&["verify", s(&input), s(&back)]).contains("IDENTICAL"), "{args:?}");
        assert!(good(&["inspect", s(&krc)]).contains("KRC1"));
    }
}

#[test]
fn nothing_is_overwritten_and_damage_is_noticed() {
    let dir = Dir::new("damage");
    let input = dir.file("in", &sample());
    let krc = dir.0.join("in.krc");
    good(&["compress", s(&input)]);
    assert!(bad(&["compress", s(&input)]).contains("already exists"));
    let bytes = std::fs::read(&krc).unwrap();
    let back = dir.0.join("back");
    for i in 0..40 {
        let mut b = bytes.clone();
        let at = i * b.len() / 40;
        if i % 4 == 0 {
            b.truncate(at)
        } else {
            b[at] ^= 1 << (i % 8)
        }
        let broken = dir.file("broken.krc", &b);
        bad(&["decompress", s(&broken), "--output", s(&back)]);
        assert!(!back.exists(), "a failed run leaves no output behind");
    }
    let other = dir.file("other", b"something else");
    bad(&["verify", s(&input), s(&other)]);
    bad(&["decompress", s(&input), "--output", s(&back)]);
    assert!(bad(&["decompress", s(&krc), "--output", s(&back), "--memory-limit", "10K"]).contains("limit"));
    bad(&["compress", s(&input), "--force", "--disable", "magic"]);
    bad(&["compress", s(&input), "--force", "--chunk", "1000"]);
    bad(&["compress", s(&input), "--force", "--io-limit", "0"]);
    assert_eq!(std::fs::read(&input).unwrap(), sample());
}

#[test]
fn shared_archives_depend_on_the_database_until_exported() {
    let dir = Dir::new("shared");
    let base = dir.0.join("base");
    let first = dir.file("a", &sample());
    let mut d = sample();
    d[100_000] ^= 1;
    let second = dir.file("b", &d);
    for f in [&first, &second] {
        let out = good(&["compress", s(f), "--mode", "shared", "--base", s(&base)]);
        assert!(out.contains("grew by") && out.contains("verified"), "{out}");
    }
    let (krc, back) = (dir.0.join("b.krc"), dir.0.join("back"));
    assert!(bad(&["decompress", s(&krc), "--output", s(&back)]).contains("reference database"));
    good(&["decompress", s(&krc), "--output", s(&back), "--base", s(&base)]);
    assert_eq!(std::fs::read(&back).unwrap(), d);
    assert!(good(&["database", "stats", s(&base)]).contains("packs 2"));
    assert!(good(&["database", "verify", s(&base)]).contains("intact"));
    let alone = dir.0.join("alone.krc");
    good(&["database", "export", s(&krc), "--base", s(&base), "--output", s(&alone)]);
    std::fs::remove_dir_all(&base).unwrap();
    good(&["decompress", s(&alone), "--output", s(&back), "--force"]);
    assert_eq!(std::fs::read(&back).unwrap(), d);
}

#[test]
fn the_research_commands_run() {
    let dir = Dir::new("research");
    let input = dir.file("in", &sample().repeat(3));
    let rows = dir.0.join("rows.jsonl");
    assert!(good(&["analyze", s(&input)]).contains("entropy"));
    let out = good(&[
        "compare",
        s(&input),
        "--algorithms",
        "classic,experimental,experimental:fast:math+dedup,zstd,lzma,brotli,lz4,raw",
    ]);
    assert_eq!(out.matches("yes / yes").count(), 8, "{out}");
    good(&["benchmark", s(&input), "--algorithms", "raw,experimental", "--repeat", "2", "--json", s(&rows)]);
    for format in ["markdown", "csv", "json"] {
        assert!(good(&["report", s(&rows), "--format", format]).contains("experimental"));
    }
    let log = dir.0.join("lab.jsonl");
    let out = good(&["research", s(&input), "--iterations", "3", "--time-budget", "20s", "--json", s(&log)]);
    assert!(out.contains("never saw"), "{out}");
    assert!(std::fs::read_to_string(&log).unwrap().lines().count() >= 3);
    // Files that somebody may still be writing are left alone.
    let o = run(&["benchmark-directory", s(&dir.0)]);
    assert!(String::from_utf8_lossy(&o.stderr).contains("ten minutes"));
}

#[test]
fn an_archive_cannot_fill_the_disk() {
    use repacore_core::{Limits, krc};
    let dir = Dir::new("space");
    let input = dir.file("in", &[0; 5000]);
    good(&["compress", s(&input)]);
    let bytes = std::fs::read(dir.0.join("in.krc")).unwrap();
    let a = krc::Archive::parse(&bytes, &Limits::default()).unwrap();
    let mut w = krc::Writer::new(std::io::Cursor::new(Vec::new())).unwrap();
    a.sections.iter().for_each(|x| w.section(x.tag, x.payload).unwrap());
    let header = krc::Header { original_size: 1 << 44, ..a.header.clone() };
    let huge = dir.file("huge.krc", &w.finish(&header).unwrap().0.into_inner());
    assert!(bad(&["decompress", s(&huge), "--output", s(&dir.0.join("back"))]).contains("are free"));
}
