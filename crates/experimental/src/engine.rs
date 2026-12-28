//! Writing and reading Experimental archives.

use crate::layout::{Base, External, Layout, analyse};
use crate::layout::{Plan, slices};
use crate::leaf::{self, Kind};
use crate::lru::{Lru, WORK};
use crate::{Config, ENGINE_VERSION, Stats, select};
use repacore_core::bytes::{Reader, put_uv};
use repacore_core::krc::{Archive, Engine, Header, Mode, Writer};
use repacore_core::{Error, Limits, Result, corrupt, io, pool};
use repacore_dag::{Graph, Piece};
use repacore_entropy::Codec;
use repacore_math::Generator;
use std::collections::HashMap;
use std::io::{Seek, Write};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub const LEAF: u8 = 16;
const GRAPH: u8 = 17;
/// Most memory the model of one leaf takes.
const MODEL: u64 = 160 << 20;

/// Receives leaves that are to be kept in a reference database instead of the archive.
pub trait Store {
    /// `segments` are hash and length of the deduplication segments that make up the leaf.
    fn put(&mut self, sha: [u8; 32], len: u64, coded: &[u8], segments: &[(u64, u64)]) -> Result<()>;
}

/// Work against a reference database: the archive then depends on it.
pub struct Shared<'a> {
    pub base: &'a dyn Base,
    /// Where new data goes; without it new data stays in the archive.
    pub store: Option<&'a mut dyn Store>,
}

/// Progress of a compression.
pub struct Tick<'a> {
    pub done: u64,
    pub stored: u64,
    pub algorithm: &'a str,
    pub duplicate: u64,
    pub chunks: u64,
    pub unique_chunks: u64,
}

pub fn compress<W: Write + Seek>(
    data: &[u8],
    cfg: &Config,
    shared: Option<Shared>,
    out: W,
    progress: &(dyn Fn(&Tick) + Sync),
) -> Result<(W, Stats)> {
    cfg.check()?;
    let mut w = Writer::new(out)?;
    let (base, mut store) = shared.map_or((None, None), |s| (Some(s.base), s.store));
    let Layout { leaves, pieces, segments, mut stats } = analyse(data, cfg, base)?;
    let mut depends = false;
    let graph = Graph::build(&pieces, cfg.parts.has("hierarchy"));
    stats.rules = graph.grammar.rules.len() as u64;
    let sharing = store.is_some();
    let (duplicate, chunks, unique_chunks) = (stats.duplicate, stats.chunks, stats.unique_chunks);
    let (done, stored) = (AtomicU64::new(duplicate), AtomicU64::new(0));
    // Called from all threads, also from within large leaves.
    let tell = |algorithm: &str, coded: u64, written: u64| {
        let done = done.fetch_add(coded, Relaxed) + coded;
        let stored = stored.fetch_add(written, Relaxed) + written;
        progress(&Tick { done, stored, algorithm, duplicate, chunks, unique_chunks });
    };
    let job = |i: usize| -> Result<(leaf::Coded, Option<[u8; 32]>)> {
        let c = leaf::encode(data, &leaves[i], cfg, &|name, n| tell(name, n, 0))?;
        let sha = match &leaves[i] {
            Plan::Literal(r) if sharing => Some(io::sha256(&slices(data, r))),
            Plan::Video(v) if sharing => Some(io::sha256(&data[v.range.clone()])),
            _ => None,
        };
        Ok((c, sha))
    };
    pool::ordered(cfg.threads, leaves.len(), job, |i, (c, sha)| {
        let len = leaf::head(&c.bytes)?.len;
        match (&mut store, sha) {
            (Some(s), Some(sha)) => {
                s.put(sha, len, &c.bytes, segments.get(&(i as u32)).map_or(&[], Vec::as_slice))?;
                w.section(LEAF, &leaf::external(&sha, len))?;
                depends = true;
            }
            _ => w.section(LEAF, &c.bytes)?,
        }
        depends |= c.kind == Kind::External;
        tell(&c.codec, 0, c.bytes.len() as u64);
        for (map, name) in [(&mut stats.kinds, format!("{:?}", c.kind)), (&mut stats.codecs, c.codec)] {
            let e = map.entry(name).or_default();
            *e = [e[0] + 1, e[1] + len, e[2] + c.bytes.len() as u64];
        }
        Ok(())
    })?;
    let plain = graph.encode();
    let (_, codec, coded) =
        select::pack(&plain, &Config { parts: cfg.parts.without(crate::Parts::named("transforms")?), ..*cfg })?;
    let mut o = vec![codec as u8];
    put_uv(&mut o, plain.len() as u64);
    o.extend(coded);
    stats.graph = o.len() as u64;
    w.section(GRAPH, &o)?;
    let mode = if depends { Mode::Shared } else { Mode::Standalone };
    let header = Header {
        engine: Engine::Experimental,
        mode,
        flags: 0,
        engine_version: ENGINE_VERSION,
        original_size: data.len() as u64,
        sha256: io::sha256(data),
    };
    let (w, total) = w.finish(&header)?;
    stats.total = total;
    Ok((w, stats))
}

/// The checked structure of an archive.
struct Opened<'a> {
    leaves: Vec<&'a [u8]>,
    /// Original length of every leaf.
    lens: Vec<u64>,
    graph: Graph,
}

fn open<'a>(a: &'a Archive<'a>, lim: &Limits) -> Result<Opened<'a>> {
    if a.header.engine != Engine::Experimental || a.header.engine_version != ENGINE_VERSION {
        return Err(Error::Unsupported("engine version".into()));
    }
    let leaves: Vec<&[u8]> = a.all(LEAF).map(|s| s.payload).collect();
    let mut lens = Vec::with_capacity(leaves.len());
    for (i, l) in leaves.iter().enumerate() {
        let h = leaf::head(l)?;
        if let Some(b) = leaf::base(&h)? {
            // A base must come earlier and must not itself need a base: decoding never recurses.
            let fine = (b.leaf as usize) < i
                && leaf::base(&leaf::head(leaves[b.leaf as usize])?)?.is_none()
                && b.at.checked_add(b.len).is_some_and(|e| e <= lens[b.leaf as usize]);
            if !fine {
                return corrupt("base of a leaf");
            }
        }
        if h.len > lim.output {
            return Err(Error::Limit(format!("leaf of {} bytes", h.len)));
        }
        lens.push(h.len);
    }
    let mut r = Reader::new(a.one(GRAPH)?);
    let codec = Codec::from_id(r.u8()?)?;
    let len = lim.alloc(r.uv()?, "graph")?;
    let graph = Graph::decode(&codec.decode(r.take(r.remaining())?, len)?, &lens, lim)?;
    Ok(Opened { leaves, lens, graph })
}

/// Copies an archive with every external leaf replaced by its data, which makes it standalone.
/// `fetch` returns the coded leaf as the reference database holds it.
pub fn embed<W: Write + Seek>(a: &Archive, fetch: &dyn Fn(&[u8; 32]) -> Result<Vec<u8>>, out: W) -> Result<(W, u64)> {
    let mut w = Writer::new(out)?;
    for s in &a.sections {
        let d = s.checked()?;
        if s.tag == LEAF {
            let mut h = leaf::head(d)?;
            if h.kind == Kind::External {
                let coded = fetch(&h.body.array()?)?;
                if leaf::head(&coded)?.len != h.len {
                    return corrupt("leaf of the reference database has another length");
                }
                w.section(LEAF, &coded)?;
                continue;
            }
        }
        w.section(s.tag, d)?;
    }
    w.finish(&Header { mode: Mode::Standalone, ..a.header.clone() })
}

struct Hashed<'a> {
    out: &'a mut dyn Write,
    sha: io::Hasher,
}

impl Hashed<'_> {
    fn put(&mut self, d: &[u8]) -> Result<()> {
        self.sha.update(d);
        Ok(self.out.write_all(d)?)
    }
}

/// Restores the file and checks its SHA-256.
pub fn decompress(
    a: &Archive,
    external: External,
    lim: &Limits,
    threads: usize,
    out: &mut dyn Write,
    progress: &mut dyn FnMut(u64),
) -> Result<()> {
    let Opened { leaves, lens, graph } = open(a, lim)?;
    let sections: Vec<_> = a.all(LEAF).collect();
    let mut left = a.header.original_size;
    let mut out = Hashed { out, sha: io::Hasher::default() };
    let mut pieces = graph.expand().peekable();
    let (mut cache, mut lru): (HashMap<u32, Vec<u8>>, Lru) = Default::default();
    let budget = lim.memory / 2;
    // A leaf at work takes its output, its coded parts and a model.
    let largest =
        lens.iter().zip(&leaves).filter(|(_, d)| d[0] != Kind::Generated as u8).map(|(&n, _)| n).max().unwrap_or(0);
    let threads = threads.min((budget / largest.saturating_mul(2).saturating_add(MODEL)) as usize).max(1);
    // Short of memory, leaves are decoded again and again; a hostile archive could make that endless.
    // What counts is the output so far, not the size that the archive claims.
    let (mut work, mut produced) = (0u64, 0u64);
    let mut spend = |n: u64, produced: u64| {
        work = work.saturating_add(n);
        let fair = work <= produced.saturating_mul(WORK).saturating_add(lim.memory);
        let help = "restoring takes too much work for this memory limit; a higher one may help";
        if fair { Ok(()) } else { Err(Error::Limit(help.into())) }
    };
    while pieces.peek().is_some() {
        // Take pieces until enough new leaves are waiting to keep all threads busy.
        let (mut batch, mut jobs, mut need): (Vec<Piece>, Vec<u32>, u64) = (Vec::new(), Vec::new(), 0);
        while let Some(&p) = pieces.peek() {
            let h = leaf::head(leaves[p.leaf as usize])?;
            if h.kind != Kind::Generated {
                let base = leaf::base(&h)?.map(|b| b.leaf);
                let new: Vec<u32> =
                    base.into_iter().chain([p.leaf]).filter(|l| !cache.contains_key(l) && !jobs.contains(l)).collect();
                let more: u64 = new.iter().map(|&l| lens[l as usize]).sum();
                if !batch.is_empty() && (jobs.len() + new.len() > threads * 2 || need + more > budget / 2) {
                    break;
                }
                need += more;
                jobs.extend(new);
            }
            batch.push(p);
            pieces.next();
            if batch.len() >= 1 << 16 {
                break;
            }
        }
        let before = lru.clock;
        for p in &batch {
            let base = leaf::base(&leaf::head(leaves[p.leaf as usize])?)?.map(|b| b.leaf);
            for l in base.into_iter().chain([p.leaf]) {
                lru.touch(l);
            }
        }
        while lru.held + need > budget {
            let Some(old) = lru.evict(before) else { break };
            cache.remove(&old);
        }
        // Bases first, then the leaves that need them.
        jobs.sort_unstable();
        jobs.dedup();
        let (mut first, mut second) = (Vec::new(), Vec::new());
        for l in jobs {
            let list = if leaf::base(&leaf::head(leaves[l as usize])?)?.is_none() { &mut first } else { &mut second };
            list.push(l);
        }
        spend(need, produced)?;
        for list in [first, second] {
            let mut made = Vec::with_capacity(list.len());
            let job = |i: usize| -> Result<Vec<u8>> {
                let h = leaf::head(sections[list[i] as usize].checked()?)?;
                let base = match leaf::base(&h)? {
                    Some(b) => match cache.get(&b.leaf) {
                        Some(c) => &c[b.at as usize..(b.at + b.len) as usize],
                        // Only generated leaves are never in the cache.
                        None => return corrupt("base of a leaf is not data"),
                    },
                    None => &[],
                };
                leaf::decode(h, base, external, lim)
            };
            pool::ordered(threads, list.len(), job, |i, d| {
                made.push((list[i], d));
                Ok(())
            })?;
            for (l, d) in made {
                lru.insert(l, d.len() as u64);
                cache.insert(l, d);
            }
        }
        for p in batch {
            left = left.checked_sub(p.len).map_or_else(|| corrupt("archive restores more than it declares"), Ok)?;
            produced += p.len;
            match cache.get(&p.leaf) {
                Some(c) => {
                    out.put(&c[p.at as usize..(p.at + p.len) as usize])?;
                    progress(p.len);
                }
                None => {
                    if (p.at, p.len) != (0, lens[p.leaf as usize]) {
                        return corrupt("part of a generated leaf");
                    }
                    spend(sections[p.leaf as usize].payload.len() as u64, produced)?;
                    let h = leaf::head(sections[p.leaf as usize].checked()?)?;
                    let mut g = Generator::new(leaf::program(&h)?);
                    let (mut todo, mut buf) = (p.len, Vec::new());
                    while todo > 0 {
                        let n = todo.min(1 << 20);
                        buf.clear();
                        g.fill(n as usize, &mut buf);
                        out.put(&buf)?;
                        progress(n);
                        todo -= n;
                    }
                }
            }
        }
    }
    if left > 0 {
        return corrupt("archive restores less than it declares");
    }
    if out.sha.finish() != a.header.sha256 {
        return Err(Error::Integrity("SHA-256 of the restored file differs".into()));
    }
    Ok(())
}

/// Contents of an archive without decoding the data.
#[derive(Debug, Default)]
pub struct Info {
    /// Per kind: leaves, original bytes, stored bytes.
    pub kinds: std::collections::BTreeMap<String, [u64; 3]>,
    pub atoms: usize,
    pub rules: usize,
    pub symbols: usize,
    /// Stored bytes of the graph.
    pub graph: u64,
    /// Leaves that a reference database must supply.
    pub external: Vec<[u8; 32]>,
}

pub fn inspect(a: &Archive, lim: &Limits) -> Result<Info> {
    let Opened { leaves, graph, .. } = open(a, lim)?;
    let mut i = Info {
        atoms: graph.atoms.len(),
        rules: graph.grammar.rules.len(),
        symbols: graph.grammar.symbols(),
        graph: a.one(GRAPH)?.len() as u64,
        ..Info::default()
    };
    for l in leaves {
        let mut h = leaf::head(l)?;
        let e = i.kinds.entry(format!("{:?}", h.kind)).or_default();
        *e = [e[0] + 1, e[1].saturating_add(h.len), e[2] + l.len() as u64];
        if h.kind == Kind::External {
            i.external.push(h.body.array()?);
        }
    }
    Ok(i)
}
