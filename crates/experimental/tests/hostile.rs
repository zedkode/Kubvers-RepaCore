//! Inputs and archives made to hurt: each must end quickly, with the right bytes or an error.

use repacore_core::bytes::put_uv;
use repacore_core::krc::{Archive, Engine, Header, Mode, Writer};
use repacore_core::{Error, Limits, Result, io::sha256};
use repacore_dag::{Graph, Piece};
use repacore_experimental::{Config, LEAF, Level, compress, decompress};
use std::io::Cursor;
use std::time::{Duration, Instant};

const GRAPH: u8 = 17;

fn noise(n: usize, mut x: u64) -> Vec<u8> {
    let step = |_| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        // Without the product the engine recognises the generator, and nothing is noise any more.
        (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as u8
    };
    (0..n).map(step).collect()
}

fn unpack(krc: &[u8], lim: &Limits) -> Result<Vec<u8>> {
    let a = Archive::parse(krc, lim)?;
    let mut out = Vec::new();
    decompress(&a, &|_| Err(Error::Unsupported("none".into())), lim, 2, &mut out, &mut |_| {})?;
    Ok(out)
}

/// An archive with these leaves and this graph; `size` is what the header claims.
fn archive(leaves: &[Vec<u8>], graph: &[u8], size: u64) -> Vec<u8> {
    let mut w = Writer::new(Cursor::new(Vec::new())).unwrap();
    leaves.iter().for_each(|l| w.section(LEAF, l).unwrap());
    let mut g = vec![7];
    put_uv(&mut g, graph.len() as u64);
    g.extend(zstd::bulk::compress(graph, 1).unwrap());
    w.section(GRAPH, &g).unwrap();
    let header = Header {
        engine: Engine::Experimental,
        mode: Mode::Standalone,
        flags: 0,
        engine_version: 1,
        original_size: size,
        sha256: sha256(b""),
    };
    w.finish(&header).unwrap().0.into_inner()
}

/// A literal leaf of zeros, coded with zstd.
fn zeros(n: usize) -> Vec<u8> {
    let mut o = vec![0];
    put_uv(&mut o, n as u64);
    o.extend([0, 7]);
    put_uv(&mut o, n as u64);
    let z = zstd::bulk::compress(&vec![0; n], 1).unwrap();
    put_uv(&mut o, z.len() as u64);
    o.extend(z);
    o
}

fn limited(r: Result<Vec<u8>>) {
    assert!(matches!(r, Err(Error::Limit(_))), "{:?}", r.map(|d| d.len()));
}

fn quickly<T>(what: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let r = what();
    assert!(start.elapsed() < Duration::from_secs(20), "took {:?}", start.elapsed());
    r
}

#[test]
fn a_base_that_looks_like_a_zstd_dictionary_is_only_data() {
    let mut base = noise(9000, 77);
    base[..4].copy_from_slice(&[0x37, 0xa4, 0x30, 0xec]);
    let mut edited = base.clone();
    (0..12).for_each(|i| edited[700 * i + 300] ^= 1);
    let d = [base.clone(), noise(80_000, 5), edited, noise(3000, 6)].concat();
    let normal = Config::new(Level::Normal, 1);
    let cfg = Config { chunk: 1 << 10, block: 16 << 10, parts: normal.parts, ..normal };
    let krc = compress(&d, &cfg, None, Cursor::new(Vec::new()), &|_| {}).unwrap().0.into_inner();
    assert_eq!(unpack(&krc, &Limits::default()).unwrap(), d);
}

#[test]
fn work_without_output_is_limited() {
    let lim = Limits { memory: 192 << 20, ..Limits::default() };
    // More leaves than fit in memory, used one byte at a time in turn.
    let n = 40 << 20;
    let leaves = vec![zeros(n); 8];
    let pieces: Vec<Piece> = (0..60_000).map(|i| Piece { leaf: i % 8, at: u64::from(i), len: 1 }).collect();
    // The size in the header is the archive's own claim and must not buy it more time.
    for size in [60_000, 1 << 44] {
        let krc = archive(&leaves, &Graph::build(&pieces, true).encode(), size);
        limited(quickly(|| unpack(&krc, &lim)));
    }

    // One byte from a period of a megabyte, over and over.
    let mut leaf = vec![1, 1, 0];
    put_uv(&mut leaf, 1 << 20);
    leaf.extend(noise(1 << 20, 3));
    let pieces = vec![Piece { leaf: 0, at: 0, len: 1 }; 3_000_000];
    let krc = archive(&[leaf], &Graph::build(&pieces, true).encode(), 3_000_000);
    assert!(quickly(|| unpack(&krc, &lim)).is_err());
}

#[test]
fn sizes_that_do_not_fit_are_errors() {
    let lim = Limits { memory: 64 << 20, ..Limits::default() };
    // Tens of millions of atoms from a few kilobytes.
    let mut graph = Vec::new();
    put_uv(&mut graph, 15 << 20);
    graph.resize(62 << 20, 0);
    let krc = archive(&[zeros(10)], &graph, 10);
    limited(quickly(|| unpack(&krc, &lim)));
    for kind in 0..7 {
        let mut leaf = vec![kind];
        put_uv(&mut leaf, u64::MAX);
        leaf.extend([0; 40]);
        let pieces = [Piece { leaf: 0, at: 0, len: 5 }, Piece { leaf: 1, at: 0, len: 5 }];
        let krc = archive(&[leaf.clone(), leaf], &Graph::build(&pieces, true).encode(), 10);
        assert!(quickly(|| unpack(&krc, &lim)).is_err(), "kind {kind}");
        let a = Archive::parse(&krc, &lim).unwrap();
        assert!(repacore_experimental::inspect(&a, &lim).is_err(), "kind {kind}");
    }
}

#[test]
fn scattered_repeats_do_not_exceed_what_our_own_decoder_accepts() {
    // Small pieces taken in turn from more leaves than fit in memory.
    let mut d = noise(6 << 20, 21);
    for i in 0..6000 {
        let at = ((i % 6) << 20) + i / 6 * 1000;
        d.extend_from_within(at..at + 1536);
    }
    let lim = Limits { memory: 8 << 20, ..Limits::default() };
    for level in [Level::Fast, Level::Normal] {
        let cfg = Config { chunk: 256, block: 1 << 20, memory: lim.memory, ..Config::new(level, 4) };
        let krc = compress(&d, &cfg, None, Cursor::new(Vec::new()), &|_| {}).unwrap().0.into_inner();
        assert!(quickly(|| unpack(&krc, &lim)).unwrap() == d);
        // The repeats are taken all the same, only from smaller leaves.
        assert!(krc.len() < 11 << 20, "{}", krc.len());
    }
}
