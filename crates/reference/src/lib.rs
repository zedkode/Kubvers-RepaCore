//! RepaBase: a persistent collection of leaves that several archives share. An archive made
//! against it is small only because the data is here; both are needed to restore a file, and both
//! count when sizes are compared.
//!
//! The database is a directory of immutable pack files, one per archive that brought new data. A
//! pack is a KRC container with the coded leaves and an index of the segments they consist of.

use repacore_core::bytes::{Reader, put_uv};
use repacore_core::io::{Mapped, hex, sha256, sync_dir};
use repacore_core::key::hash64;
use repacore_core::krc::{Archive, Engine, Header, Mode, Writer};
use repacore_core::{Error, Limits, Result, corrupt};
use repacore_experimental::{Base, Known, LEAF, Store, decode_alone};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

const INDEX: u8 = 32;

struct Pack {
    path: PathBuf,
    data: Mapped,
}

#[derive(Clone, Copy)]
struct Place {
    pack: u32,
    leaf: u32,
    len: u64,
}

#[derive(Clone, Copy)]
struct Segment {
    leaf: [u8; 32],
    leaf_len: u64,
    at: u64,
    len: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub packs: u64,
    pub leaves: u64,
    pub segments: u64,
    /// Bytes of original data held.
    pub original: u64,
    /// Bytes of all pack files: what the database really costs.
    pub stored: u64,
    /// The part of `stored` that is index.
    pub index: u64,
}

/// Name and contents of a decoded leaf.
type Cached = ([u8; 32], Arc<Vec<u8>>);

pub struct RepaBase {
    dir: PathBuf,
    limits: Limits,
    packs: Vec<Pack>,
    leaves: HashMap<[u8; 32], Place>,
    segments: HashMap<u64, Vec<Segment>>,
    totals: Totals,
    damaged: Vec<String>,
    /// Decoded leaves for comparisons, newest last.
    cache: Mutex<Vec<Cached>>,
}

impl RepaBase {
    /// Opens a database, or creates its directory.
    pub fn open(dir: &Path, limits: Limits) -> Result<Self> {
        std::fs::create_dir_all(dir.join("packs"))?;
        let mut b = Self {
            dir: dir.into(),
            limits,
            packs: Vec::new(),
            leaves: HashMap::new(),
            segments: HashMap::new(),
            totals: Totals::default(),
            damaged: Vec::new(),
            cache: Mutex::default(),
        };
        for p in b.listed()? {
            if let Err(e) = b.load(p.clone()) {
                b.damaged.push(format!("{}: {e}", p.display()));
            }
        }
        Ok(b)
    }

    fn listed(&self) -> Result<Vec<PathBuf>> {
        let all = std::fs::read_dir(self.dir.join("packs"))?.map(|e| Ok(e?.path())).collect::<Result<Vec<_>>>()?;
        let mut packs: Vec<_> = all.into_iter().filter(|p| p.extension().is_some_and(|e| e == "krb")).collect();
        packs.sort();
        Ok(packs)
    }

    /// Packs that cannot be read at all. Archives that do not need them still work.
    pub fn damaged(&self) -> &[String] {
        &self.damaged
    }

    pub fn totals(&self) -> Totals {
        self.totals
    }

    fn load(&mut self, path: PathBuf) -> Result<()> {
        let data = Mapped::open(&path)?;
        let a = Archive::parse(&data, &self.limits)?;
        let count = a.all(LEAF).count();
        let index = a.one(INDEX)?;
        let mut r = Reader::new(index);
        let (mut leaves, mut segments) = (Vec::new(), Vec::new());
        for i in 0..count {
            let sha: [u8; 32] = r.array()?;
            let (len, parts) = (r.uv()?, r.uv_usize()?);
            leaves.push((sha, Place { pack: self.packs.len() as u32, leaf: i as u32, len }));
            let mut at = 0u64;
            for _ in 0..parts {
                let (hash, n) = (u64::from_le_bytes(r.array()?), r.uv()?);
                let Some(end) = at.checked_add(n).filter(|&e| e <= len) else { return corrupt("pack index") };
                segments.push((hash, Segment { leaf: sha, leaf_len: len, at, len: n }));
                at = end;
            }
        }
        r.finish()?;
        // Nothing of a pack counts unless all of it could be read.
        self.totals.packs += 1;
        self.totals.leaves += count as u64;
        self.totals.segments += segments.len() as u64;
        self.totals.original += leaves.iter().map(|l| l.1.len).sum::<u64>();
        self.totals.stored += data.len() as u64;
        self.totals.index += index.len() as u64;
        // A leaf is only stored twice when its older copy is damaged: the newer one wins.
        self.leaves.extend(leaves);
        segments.into_iter().for_each(|(hash, s)| self.segments.entry(hash).or_default().push(s));
        self.packs.push(Pack { path, data });
        Ok(())
    }

    /// The leaf as stored, checked against the pack's checksum.
    pub fn coded(&self, sha: &[u8; 32]) -> Result<Vec<u8>> {
        let Some(p) = self.leaves.get(sha) else {
            return Err(Error::Integrity(format!("the reference database lacks leaf {}", hex(sha))));
        };
        let pack = &self.packs[p.pack as usize];
        let a = Archive::parse(&pack.data, &self.limits)?;
        let s = a.all(LEAF).nth(p.leaf as usize).map_or_else(|| corrupt("pack changed"), Ok)?;
        Ok(s.checked()?.to_vec())
    }

    /// The original bytes of a leaf, checked against its name.
    pub fn leaf(&self, sha: &[u8; 32]) -> Result<Vec<u8>> {
        let d = decode_alone(&self.coded(sha)?, &self.limits)?;
        if sha256(&d) != *sha {
            return Err(Error::Integrity(format!("leaf {} is damaged", hex(sha))));
        }
        Ok(d)
    }

    fn cached(&self, sha: &[u8; 32]) -> Result<Arc<Vec<u8>>> {
        let mut c = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = c.iter().position(|e| e.0 == *sha) {
            let e = c.remove(i);
            c.push(e);
        } else {
            let d = Arc::new(self.leaf(sha)?);
            c.push((*sha, d));
            while c.len() > 1 && c.iter().map(|e| e.1.len() as u64).sum::<u64>() > self.limits.memory / 4 {
                c.remove(0);
            }
        }
        c.last().map_or_else(|| corrupt("cache"), |e| Ok(e.1.clone()))
    }

    /// Decodes everything and compares it with its SHA-256. Returns the damaged leaves.
    pub fn verify(&self) -> Vec<String> {
        let mut bad = self.damaged.clone();
        for p in &self.packs {
            if let Err(e) = Archive::parse(&p.data, &self.limits).and_then(|a| a.one(INDEX).map(|_| ())) {
                bad.push(format!("{}: {e}", p.path.display()));
            }
        }
        let mut names: Vec<_> = self.leaves.keys().collect();
        names.sort();
        bad.extend(names.into_iter().filter_map(|n| self.leaf(n).err().map(|e| format!("{}: {e}", hex(n)))));
        bad
    }

    /// Starts collecting new leaves; only one process may do so at a time. Nothing is visible
    /// until [`Addition::commit`].
    pub fn add(&self) -> Result<Addition<'_>> {
        if let Some(d) = self.damaged.first() {
            return Err(Error::Integrity(format!("the reference database is damaged, nothing is added ({d})")));
        }
        let lock = File::create(self.dir.join("lock"))?;
        lock.try_lock()
            .map_err(|_| Error::Unsupported("another process is adding to this reference database".into()))?;
        let packs = self.listed()?;
        if !packs.iter().eq(self.packs.iter().map(|p| &p.path)) {
            return Err(Error::Unsupported("the reference database changed meanwhile; try again".into()));
        }
        let number = |p: &PathBuf| p.file_stem()?.to_str()?.parse::<u32>().ok();
        let next = packs.iter().filter_map(number).max().unwrap_or(0) + 1;
        let to = self.dir.join("packs").join(format!("{next:08}.krb"));
        let temporary = to.with_extension("tmp");
        let file = File::create(&temporary)?;
        Ok(Addition {
            base: self,
            _lock: lock,
            to,
            temporary,
            writer: Some(Writer::new(BufWriter::with_capacity(1 << 20, file))?),
            new: HashSet::new(),
            index: Vec::new(),
            original: 0,
        })
    }
}

impl Base for RepaBase {
    fn find(&self, segment: &[u8]) -> Option<Known> {
        let list = self.segments.get(&hash64(segment))?;
        let s = list.iter().filter(|s| s.len == segment.len() as u64).find(|s| {
            let same = |d: Arc<Vec<u8>>| d.get(s.at as usize..(s.at + s.len) as usize) == Some(segment);
            self.cached(&s.leaf).is_ok_and(same)
        })?;
        Some(Known { leaf: s.leaf, leaf_len: s.leaf_len, at: s.at })
    }

    fn holds(&self, leaf: &[u8; 32], len: u64) -> bool {
        // Only an undamaged copy counts.
        self.leaves.get(leaf).is_some_and(|p| p.len == len) && self.coded(leaf).is_ok()
    }
}

/// New leaves of one archive, on their way into a pack.
pub struct Addition<'a> {
    base: &'a RepaBase,
    _lock: File,
    to: PathBuf,
    temporary: PathBuf,
    writer: Option<Writer<BufWriter<File>>>,
    new: HashSet<[u8; 32]>,
    index: Vec<u8>,
    original: u64,
}

impl Store for Addition<'_> {
    fn put(&mut self, sha: [u8; 32], len: u64, coded: &[u8], segments: &[(u64, u64)]) -> Result<()> {
        let held = self.base.holds(&sha, len);
        let Some(w) = self.writer.as_mut().filter(|_| !held && self.new.insert(sha)) else { return Ok(()) };
        w.section(LEAF, coded)?;
        self.index.extend(sha);
        put_uv(&mut self.index, len);
        put_uv(&mut self.index, segments.len() as u64);
        for &(hash, n) in segments {
            self.index.extend(hash.to_le_bytes());
            put_uv(&mut self.index, n);
        }
        self.original += len;
        Ok(())
    }
}

impl Addition<'_> {
    /// Makes the new pack part of the database and returns its size. Must happen before the archive
    /// that needs it becomes visible.
    pub fn commit(mut self) -> Result<u64> {
        let Some(mut w) = self.writer.take().filter(|_| !self.index.is_empty()) else { return Ok(0) };
        w.section(INDEX, &self.index)?;
        let header = Header {
            engine: Engine::Experimental,
            mode: Mode::Shared,
            flags: 0,
            engine_version: 1,
            original_size: self.original,
            sha256: sha256(&self.index),
        };
        let (w, size) = w.finish(&header)?;
        w.into_inner().map_err(|e| Error::Io(e.into_error()))?.sync_all()?;
        std::fs::rename(&self.temporary, &self.to)?;
        sync_dir(&self.to)?;
        Ok(size)
    }
}

impl Drop for Addition<'_> {
    fn drop(&mut self) {
        // Gone already after a commit.
        let _ = std::fs::remove_file(&self.temporary);
    }
}
