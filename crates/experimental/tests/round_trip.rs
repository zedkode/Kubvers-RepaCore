//! Whole archives: exact restoration, every algorithm alone and absent, damage, determinism.

use repacore_core::krc::Archive;
use repacore_core::{Error, Limits, Result, pool};
use repacore_experimental::{Config, Level, Parts, Stats, compress, decompress, inspect};
use std::io::Cursor;

fn noise(n: usize, seed: u64) -> Vec<u8> {
    let mut x = seed | 1;
    let mut v = Vec::with_capacity(n + 8);
    while v.len() < n {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.extend((x.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ x >> 31).to_le_bytes());
    }
    v.truncate(n);
    v
}

fn text(n: usize) -> Vec<u8> {
    let words =
        ["repa", "core", "block", "strip", "frame", "memory", "stores", "every", "value", "once", "and", "refers"];
    let mut v = Vec::new();
    for r in noise(n / 3, 5) {
        v.extend(words[r as usize % words.len()].as_bytes());
        v.push(if r > 240 { b'\n' } else { b' ' });
    }
    v.truncate(n);
    v
}

/// Named inputs that between them reach every kind of leaf.
fn inputs() -> Vec<(&'static str, Vec<u8>)> {
    let counter: Vec<u8> = (0..60_000u32).flat_map(|i| (i * 3).to_le_bytes()).collect();
    let mut scratched = counter.clone();
    (0..40).for_each(|i| scratched[70_000 + i * 997] ^= 0x55);
    let block = noise(40_000, 9);
    let mut edited = block.clone();
    (0..30).for_each(|i| edited[i * 1300] ^= 1);
    let picture: Vec<u8> =
        (0..300 * 400 * 3).map(|i| ((i % 1200) / 5 + i / 1200 + (i % 3) * 40) as u8 ^ (i % 7 == 0) as u8).collect();
    let far = [block.clone(), text(300_000), noise(200_000, 3), block.clone(), edited, block.clone()].concat();
    vec![
        ("empty", vec![]),
        ("one byte", vec![42]),
        ("small", b"abc".to_vec()),
        ("zeros", vec![0; 3 << 20]),
        ("counter", counter),
        ("scratched counter", scratched),
        ("text", text(400_000)),
        ("noise", noise(500_000, 1)),
        ("picture", picture),
        ("repeats and edits", far),
        ("video", std::fs::read("../mp4/tests/data/b-refs.mp4").unwrap()),
    ]
}

/// How many times more cases than usual to try: `REPACORE_FUZZ=100 cargo test --release` fuzzes for minutes.
fn effort() -> usize {
    std::env::var("REPACORE_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(1)
}

fn config(level: Level) -> Config {
    Config { block: 128 << 10, chunk: 1 << 10, ..Config::new(level, 3) }
}

fn pack(d: &[u8], cfg: &Config) -> (Vec<u8>, Stats) {
    let (c, stats) = compress(d, cfg, None, Cursor::new(Vec::new()), &|_| {}).unwrap();
    (c.into_inner(), stats)
}

fn unpack(krc: &[u8], lim: &Limits) -> Result<Vec<u8>> {
    let a = Archive::parse(krc, lim)?;
    let mut out = Vec::new();
    let none = |_: &[u8; 32]| Err(Error::Unsupported("no database".into()));
    decompress(&a, &none, lim, 3, &mut out, &mut |_| {})?;
    inspect(&a, lim)?;
    Ok(out)
}

#[test]
fn every_level_restores_every_input() {
    let all = inputs();
    let cases: Vec<_> = [Level::Fast, Level::Normal, Level::Maximum]
        .into_iter()
        .flat_map(|l| all.iter().map(move |i| (l, i)))
        .collect();
    let job = |i: usize| {
        let (level, (name, d)) = &cases[i];
        let (krc, _) = pack(d, &config(*level));
        assert_eq!(unpack(&krc, &Limits::default()).unwrap(), *d, "{name} at {level:?}");
        assert!(krc.len() < d.len() + d.len() / 500 + 200, "{name} grew to {}", krc.len());
        assert_eq!(krc, pack(d, &Config { threads: 1, ..config(*level) }).0, "{name}: depends on thread count");
        Ok::<_, ()>(())
    };
    pool::ordered(8, cases.len(), job, |_, ()| Ok(())).unwrap();
}

#[test]
fn every_algorithm_works_alone_and_can_be_switched_off() {
    let all = inputs();
    let names = Parts::NAMES;
    let job = |i: usize| {
        let (name, d) = &all[i % all.len()];
        let part = Parts::named(names[i / all.len()]).unwrap();
        for parts in [part, Parts::ALL.without(part)] {
            let (krc, _) = pack(d, &Config { parts, finalists: 1, ..config(Level::Maximum) });
            assert_eq!(unpack(&krc, &Limits::default()).unwrap(), *d, "{name} with {:?}", parts.names());
        }
        Ok::<_, ()>(())
    };
    pool::ordered(8, all.len() * names.len(), job, |_, ()| Ok(())).unwrap();
    assert!(Parts::named("magic").is_err());
}

#[test]
fn structure_is_found_where_it_exists() {
    let all = inputs();
    let get = |n: &str| pack(&all.iter().find(|i| i.0 == n).unwrap().1, &config(Level::Maximum));
    assert!(get("zeros").0.len() < 250);
    assert!(get("counter").0.len() < 250);
    let kinds = |n: &str| get(n).1.kinds.into_keys().collect::<Vec<_>>();
    assert_eq!(kinds("counter"), ["Generated"]);
    assert_eq!(kinds("scratched counter"), ["Residual"]);
    assert_eq!(kinds("video"), ["Literal", "Video"]);
    assert!(kinds("repeats and edits").iter().any(|k| k == "Delta" || k == "Dictionary"));
    assert!(get("repeats and edits").1.duplicate > 70_000);
}

#[test]
fn limits_are_respected() {
    let d = text(400_000);
    let krc = pack(&d, &config(Level::Normal)).0;
    let small = Limits { memory: 50_000, ..Limits::default() };
    assert!(matches!(unpack(&krc, &small), Err(Error::Limit(_))));
    // Enough for the largest leaf only: leaves are evicted and decoded again.
    let tight = Limits { memory: 400_000, ..Limits::default() };
    assert_eq!(unpack(&krc, &tight).unwrap(), d);
}

/// Replaces the payload of section `n` and repairs its checksum, so that the decoder itself is tested.
fn with_payload(krc: &[u8], n: usize, change: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let a = Archive::parse(krc, &Limits::default()).unwrap();
    let mut w = repacore_core::krc::Writer::new(Cursor::new(Vec::new())).unwrap();
    let mut change = Some(change);
    for (i, s) in a.sections.iter().enumerate() {
        let mut p = s.payload.to_vec();
        if i == n
            && let Some(f) = change.take()
        {
            f(&mut p);
        }
        w.section(s.tag, &p).unwrap();
    }
    w.finish(&a.header).unwrap().0.into_inner()
}

#[test]
fn damaged_leaves_and_graphs_never_panic() {
    let samples: Vec<(Vec<u8>, usize)> = inputs()
        .into_iter()
        .map(|(_, d)| {
            let d = d[..d.len().min(300_000)].to_vec();
            let krc = pack(&d, &Config { finalists: 1, ..config(Level::Maximum) }).0;
            let n = Archive::parse(&krc, &Limits::default()).unwrap().sections.len();
            (krc, n)
        })
        .collect();
    let lim = Limits { memory: 64 << 20, output: 64 << 20 };
    let job = |i: usize| {
        let r = noise(32, i as u64 * 977 + 13);
        let (krc, sections) = &samples[i % samples.len()];
        let at = usize::from(r[0]) % sections;
        let bad = with_payload(krc, at, |p| {
            if p.is_empty() {
                return;
            }
            for k in 0..=usize::from(r[1] % 3) {
                // Half of the edits hit the first bytes, where the structure is.
                let word = usize::from(r[4 + k * 3]) | usize::from(r[5 + k * 3]) << 8;
                let i = if r[2] & 1 == 0 { word % p.len().min(40) } else { word * 251 % p.len() };
                p[i] = r[6 + k * 3];
            }
            if r[3] < 30 {
                p.truncate(p.len() / 2);
            }
        });
        let _ = unpack(&bad, &lim);
        Ok::<_, ()>(())
    };
    pool::ordered(8, 1500 * effort(), job, |_, ()| Ok(())).unwrap();
}

/// Data put together at random from pieces of every character, including edited copies of itself.
fn collage(seed: u64) -> Vec<u8> {
    let r = noise(4096, seed);
    let mut r = r.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c) as usize);
    let mut n = || r.next().unwrap();
    let mut d: Vec<u8> = Vec::new();
    for _ in 0..1 + n() % 9 {
        let len = [n() % 20, n() % 3000, n() % 70_000][n() % 3];
        let (at, step, k) = (n() % (d.len() + 1), n(), 1 + n() % 40);
        let copy = d[at..(at + len).min(d.len())].to_vec();
        match n() % 9 {
            0 => d.extend(noise(len, step as u64)),
            1 => d.extend(text(len)),
            2 => d.resize(d.len() + len, step as u8),
            3 => d.extend(noise(k, step as u64).iter().cycle().take(len)),
            4 => d.extend((0..len as u32 / 4).flat_map(|i| {
                i.wrapping_mul(i).wrapping_mul(k as u32).wrapping_add(i.wrapping_mul(step as u32)).to_le_bytes()
            })),
            5 => d.extend((0..len as u64 / 8).flat_map(|i| i.wrapping_mul(step as u64).to_be_bytes())),
            6 => d.extend(copy),
            7 => d.extend(copy.iter().enumerate().map(|(i, b)| if i % 700 == k { b ^ 1 } else { *b })),
            _ => d.extend(copy.iter().map(|b| b.wrapping_add(k as u8))),
        }
    }
    d
}

#[test]
fn anything_round_trips_with_any_settings() {
    let job = |i: usize| {
        let d = collage(i as u64 * 7919 + 3);
        let r = noise(16, i as u64 + 1);
        let mut parts = Parts::ALL;
        for name in Parts::NAMES.iter().zip(&r[4..]).filter(|x| x.1 % 4 == 0).map(|x| x.0) {
            parts = parts.without(Parts::named(name).unwrap());
        }
        let level = [Level::Fast, Level::Normal, Level::Maximum][usize::from(r[0]) % 3];
        let chunk = 256 << (r[1] % 5);
        let cfg = Config { parts, chunk, block: (16 << 10) << (r[2] % 5), threads: 2, ..Config::new(level, 2) };
        cfg.check().unwrap();
        let krc = pack(&d, &cfg).0;
        assert!(unpack(&krc, &Limits::default()).unwrap() == d, "case {i}: {cfg:?}");
        Ok::<_, ()>(())
    };
    pool::ordered(8, 200 * effort(), job, |_, ()| Ok(())).unwrap();
}
