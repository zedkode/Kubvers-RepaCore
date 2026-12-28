//! Shared archives: they need the database, and can be made independent of it.

use repacore_core::krc::{Archive, Mode};
use repacore_core::{Error, Limits, Result};
use repacore_experimental::{Config, Level, Shared, Stats, compress, decompress, embed};
use repacore_reference::RepaBase;
use std::io::Cursor;
use std::path::PathBuf;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("repabase-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Self(d)
    }
    fn open(&self) -> RepaBase {
        RepaBase::open(&self.0, Limits::default()).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn data(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed;
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8 & 0x3f
        })
        .collect()
}

fn pack(base: &RepaBase, d: &[u8]) -> (Vec<u8>, Stats, u64) {
    let cfg = Config { chunk: 1 << 10, block: 64 << 10, ..Config::new(Level::Normal, 2) };
    let mut add = base.add().unwrap();
    let shared = Shared { base, store: Some(&mut add) };
    let (c, stats) = compress(d, &cfg, Some(shared), Cursor::new(Vec::new()), &|_| {}).unwrap();
    (c.into_inner(), stats, add.commit().unwrap())
}

fn unpack(base: Option<&RepaBase>, krc: &[u8]) -> Result<Vec<u8>> {
    let lim = Limits::default();
    let a = Archive::parse(krc, &lim)?;
    let get = |s: &[u8; 32]| base.ok_or_else(|| Error::Unsupported("needs the database".into()))?.leaf(s);
    let mut out = Vec::new();
    decompress(&a, &get, &lim, 2, &mut out, &mut |_| {})?;
    Ok(out)
}

#[test]
fn the_second_archive_is_small_and_both_need_the_database() {
    let dir = Dir::new("second");
    let a = data(300_000, 1);
    let mut b = a.clone();
    b.splice(120_000..120_000, data(5_000, 2));
    let (first, _, grown) = pack(&dir.open(), &a);
    assert!(grown > 150_000, "{grown}");
    let (second, stats, grown) = pack(&dir.open(), &b);
    assert!(stats.external > 280_000 && grown < 20_000, "{stats:?} {grown}");
    assert!(first.len() < 1500 && second.len() < 1500, "{} {}", first.len(), second.len());
    let base = dir.open();
    for (krc, d) in [(&first, &a), (&second, &b)] {
        assert_eq!(Archive::parse(krc, &Limits::default()).unwrap().header.mode, Mode::Shared);
        assert_eq!(unpack(Some(&base), krc).unwrap(), *d);
        assert!(unpack(None, krc).is_err());
        // Made standalone, the archive carries its data again.
        let archive = Archive::parse(krc, &Limits::default()).unwrap();
        let alone = embed(&archive, &|s| base.coded(s), Cursor::new(Vec::new())).unwrap().0.into_inner();
        assert!(alone.len() > 150_000);
        assert_eq!(unpack(None, &alone).unwrap(), *d);
    }
    let t = base.totals();
    assert_eq!((t.packs, t.original > 300_000, base.verify().len()), (2, true, 0));
}

#[test]
fn damage_and_missing_data_are_reported() {
    let dir = Dir::new("damage");
    let (krc, ..) = pack(&dir.open(), &data(200_000, 3));
    let path = dir.0.join("packs/00000001.krb");
    let mut bytes = std::fs::read(&path).unwrap();
    let at = bytes.len() / 3;
    bytes[at] ^= 4;
    std::fs::write(&path, &bytes).unwrap();
    let base = dir.open();
    assert!(!base.verify().is_empty());
    assert!(unpack(Some(&base), &krc).is_err());
    std::fs::remove_file(&path).unwrap();
    let base = dir.open();
    assert!(matches!(unpack(Some(&base), &krc), Err(Error::Integrity(_))));
}

#[test]
fn an_abandoned_addition_leaves_no_trace_and_two_cannot_run_at_once() {
    let dir = Dir::new("abandoned");
    let base = dir.open();
    let first = base.add().unwrap();
    assert!(base.add().is_err());
    drop(first);
    assert_eq!(std::fs::read_dir(dir.0.join("packs")).unwrap().count(), 0);
    assert!(base.add().is_ok());
}

#[test]
fn a_damaged_pack_does_not_take_the_others_along() {
    let dir = Dir::new("isolated");
    let (a, b) = (data(100_000, 5), data(100_000, 6));
    let (first, ..) = pack(&dir.open(), &a);
    let (second, ..) = pack(&dir.open(), &b);
    std::fs::write(dir.0.join("packs/00000001.krb"), b"not a pack").unwrap();
    let base = dir.open();
    assert_eq!(unpack(Some(&base), &second).unwrap(), b);
    assert!(unpack(Some(&base), &first).is_err());
    assert_eq!(base.verify().len(), 1);
    assert!(base.add().is_err(), "nothing may be added while data is missing");
}

#[test]
fn a_good_copy_replaces_a_damaged_leaf() {
    let dir = Dir::new("replaced");
    let d = data(100_000, 7);
    let (old, ..) = pack(&dir.open(), &d);
    let path = dir.0.join("packs/00000001.krb");
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[5000] ^= 1;
    std::fs::write(&path, &bytes).unwrap();
    let (new, _, grown) = pack(&dir.open(), &d);
    // Only the damaged one of the two leaves is stored again.
    assert!((40_000..60_000).contains(&grown), "{grown}");
    let base = dir.open();
    assert_eq!(unpack(Some(&base), &new).unwrap(), d);
    assert_eq!(unpack(Some(&base), &old).unwrap(), d);
}

#[test]
fn numbers_of_removed_packs_are_not_needed() {
    let dir = Dir::new("gap");
    for seed in 8..11 {
        pack(&dir.open(), &data(50_000, seed));
    }
    std::fs::remove_file(dir.0.join("packs/00000002.krb")).unwrap();
    let d = data(50_000, 12);
    let (krc, ..) = pack(&dir.open(), &d);
    assert_eq!(unpack(Some(&dir.open()), &krc).unwrap(), d);
}
