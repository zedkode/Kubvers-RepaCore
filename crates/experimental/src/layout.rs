//! Analysis: splits a file into leaves and says how they make up the file.

use crate::lru::{Lru, WORK};
use crate::{Config, Parts, Stats};
use repacore_avc::{Nal, ParameterSets};
use repacore_core::key::{KeyIndex, hash64};
use repacore_core::{Limits, Result, io::sha256, pool};
use repacore_dag::{Piece, chunk};
use repacore_math::{Generator, Program, covered, find};
use std::collections::HashMap;
use std::io::Write;
use std::ops::Range;

/// Fetches a leaf of a reference database by the SHA-256 of its contents.
pub type External<'a> = &'a (dyn Fn(&[u8; 32]) -> Result<Vec<u8>> + Sync);

/// Where a known segment lives: leaf (SHA-256 and length), and offset in it.
#[derive(Debug, Clone, Copy)]
pub struct Known {
    pub leaf: [u8; 32],
    pub leaf_len: u64,
    pub at: u64,
}

/// A reference database, as the analysis sees it.
pub trait Base {
    /// Where these bytes are stored. The implementation compares the bytes, not only a hash.
    fn find(&self, segment: &[u8]) -> Option<Known>;
    /// Whether a leaf with this SHA-256 and length exists.
    fn holds(&self, leaf: &[u8; 32], len: u64) -> bool;
}

#[derive(Clone)]
pub struct Video {
    pub range: Range<usize>,
    /// Relative to `range`.
    pub nals: Vec<Nal>,
    pub prefix: usize,
    pub sets: Vec<Vec<u8>>,
}

#[derive(Clone)]
pub enum Plan {
    /// File ranges stored one after the other.
    Literal(Vec<Range<usize>>),
    Generated(Program, usize),
    Residual(Program, Range<usize>),
    Similar {
        range: Range<usize>,
        base: Piece,
        base_at: usize,
    },
    Video(Video),
    External([u8; 32], u64),
}

pub fn slices<'a>(data: &'a [u8], ranges: &[Range<usize>]) -> std::borrow::Cow<'a, [u8]> {
    match ranges {
        [one] => data[one.clone()].into(),
        many => many.iter().flat_map(|r| &data[r.clone()]).copied().collect::<Vec<u8>>().into(),
    }
}

/// One stored segment and where to find it.
#[derive(Clone, Copy)]
struct Home {
    piece: Piece,
    file: usize,
}

struct Builder<'a> {
    data: &'a [u8],
    cfg: &'a Config,
    leaves: Vec<Plan>,
    pieces: Vec<Piece>,
    /// Literal leaf being filled: index, length, byte counts.
    open: Option<(u32, usize, Box<[u32; 256]>)>,
    index: KeyIndex,
    homes: Vec<Home>,
    /// Segments by similarity sketch.
    similar: HashMap<u64, u32>,
    external: HashMap<[u8; 32], u32>,
    /// Kept only when a reference database is in use.
    segments: Option<Segments>,
    stats: Stats,
}

/// Hash and length of the segments of each leaf, in order.
pub type Segments = HashMap<u32, Vec<(u64, u64)>>;

pub struct Layout {
    pub leaves: Vec<Plan>,
    pub pieces: Vec<Piece>,
    pub segments: Segments,
    pub stats: Stats,
}

/// A stretch of the file: with its leaf, or plain data still to be cut into segments.
type Region = (Range<usize>, Option<Plan>);

pub fn analyse(data: &[u8], cfg: &Config, known: Option<&dyn Base>) -> Result<Layout> {
    let mut regions: Vec<Region> = Vec::new();
    let mut at = 0;
    for v in if cfg.parts.has("video") { video(data, cfg) } else { Vec::new() } {
        generated(data, at..v.range.start, cfg, &mut regions)?;
        at = v.range.end;
        regions.push((v.range.clone(), Some(Plan::Video(v))));
    }
    generated(data, at..data.len(), cfg, &mut regions)?;
    let mut cut = layout(data, cfg, known, &regions);
    let similar = cut.leaves.iter().any(|l| matches!(l, Plan::Similar { .. }));
    let memory = cfg.memory.min(Limits::default().memory);
    let (mut fair, mut block) = (affordable(&cut, memory), cfg.block);
    // Smaller leaves cost some context but keep the repeats.
    while !fair && block / 4 >= cfg.chunk * 16 {
        block /= 4;
        cut = layout(data, &Config { block, ..*cfg }, known, &regions);
        fair = affordable(&cut, memory);
    }
    if fair && (known.is_some() || (cut.stats.duplicate == 0 && !similar)) {
        return Ok(cut);
    }
    // Taking repeated segments out also takes context from the block coder: compare both ways.
    let whole = Config {
        parts: ["dedup", "delta", "dictionary"]
            .iter()
            .fold(cfg.parts, |p, n| Parts::named(n).map_or(p, |x| p.without(x))),
        ..*cfg
    };
    let plain = layout(data, &whole, None, &regions);
    if !fair || estimate(data, cfg, &plain)? < estimate(data, cfg, &cut)? {
        cut = plain;
    }
    Ok(cut)
}

/// Whether a decoder with this much memory stays well within the work it accepts. Small pieces
/// from more leaves than fit in memory would make it decode whole leaves again and again.
fn affordable(l: &Layout, memory: u64) -> bool {
    let len = |leaf: u32| match &l.leaves[leaf as usize] {
        Plan::Literal(r) => r.iter().map(|r| r.len() as u64).sum(),
        Plan::Residual(_, range) | Plan::Similar { range, .. } => range.len() as u64,
        Plan::Video(v) => v.range.len() as u64,
        Plan::External(_, len) => *len,
        // Never kept, and always used as a whole.
        Plan::Generated(..) => 0,
    };
    let (mut lru, mut work, mut produced) = (Lru::default(), 0, 0);
    l.pieces.iter().all(|p| {
        let base = match &l.leaves[p.leaf as usize] {
            Plan::Similar { base, .. } => Some(base.leaf),
            _ => None,
        };
        for leaf in base.into_iter().chain([p.leaf]) {
            if !lru.touch(leaf) {
                work += len(leaf);
                lru.insert(leaf, len(leaf));
                // The decoder keeps at least this much, whatever its number of threads.
                while lru.held > memory / 4 && lru.evict(lru.clock - 1).is_some() {}
            }
        }
        produced += p.len;
        work <= memory / 2 + WORK / 4 * produced
    })
}

fn layout(data: &[u8], cfg: &Config, known: Option<&dyn Base>, regions: &[Region]) -> Layout {
    let mut b = Builder {
        data,
        cfg,
        leaves: Vec::new(),
        pieces: Vec::new(),
        open: None,
        index: KeyIndex::new(1 << 24),
        homes: Vec::new(),
        similar: HashMap::new(),
        external: HashMap::new(),
        segments: known.map(|_| Segments::new()),
        stats: Stats::default(),
    };
    for (range, plan) in regions {
        let Some(plan) = plan else {
            b.segments(range.clone(), known);
            continue;
        };
        let len = range.len() as u64;
        let held = |p: &Plan| match (p, known) {
            (Plan::Video(_), Some(k)) => Some(sha256(&data[range.clone()])).filter(|s| k.holds(s, len)),
            _ => None,
        };
        let plan = match held(plan) {
            Some(sha) => {
                b.stats.external += len;
                Plan::External(sha, len)
            }
            None => plan.clone(),
        };
        b.whole(len, plan);
    }
    b.stats.pieces = b.pieces.len() as u64;
    Layout { leaves: b.leaves, pieces: b.pieces, segments: b.segments.unwrap_or_default(), stats: b.stats }
}

/// Approximate size of the leaves in which two layouts of the same file can differ, and the graph.
fn estimate(data: &[u8], cfg: &Config, l: &Layout) -> Result<u64> {
    let size = |d: &[u8]| -> Result<u64> {
        let mut e = zstd::Encoder::new(Vec::new(), 3)?;
        e.long_distance_matching(true)?;
        e.window_log(27)?;
        e.write_all(d)?;
        Ok(e.finish()?.len() as u64)
    };
    let mut sum = 8 * l.pieces.len() as u64;
    let job = |i: usize| match &l.leaves[i] {
        Plan::Literal(r) => size(&slices(data, r)),
        Plan::Similar { range, base, base_at } => {
            let d = &data[range.clone()];
            let delta = repacore_delta::encode(&data[*base_at..*base_at + base.len as usize], d);
            Ok(size(d)?.min(delta.len() as u64))
        }
        _ => Ok(0),
    };
    pool::ordered(cfg.threads, l.leaves.len(), job, |_, n| {
        sum += n + 16;
        Ok(())
    })?;
    Ok(sum)
}

/// Splits `r` into stretches that a small program reproduces and the rest.
fn generated(data: &[u8], r: Range<usize>, cfg: &Config, out: &mut Vec<Region>) -> Result<()> {
    const STEP: usize = 64 << 10;
    let mut plain = r.start;
    if cfg.parts.has("math") {
        let mut hits: Vec<Option<Program>> = Vec::new();
        let look = |i: usize| {
            let from = r.start + i * STEP;
            let block = &data[from..r.end.min(from + STEP)];
            Ok::<_, repacore_core::Error>(find(block).filter(|h| h.1 == block.len()).map(|h| h.0))
        };
        pool::ordered(cfg.threads, r.len().div_ceil(STEP), look, |_, h| {
            hits.push(h);
            Ok(())
        })?;
        for (i, hit) in hits.into_iter().enumerate() {
            let from = r.start + i * STEP;
            let Some(p) = hit.filter(|_| from >= plain) else { continue };
            let n = covered(&p, &data[from..r.end]);
            if !cheap(&p, &data[from..from + n]) {
                continue;
            }
            let m = tolerant(&p, &data[from..r.end], n);
            if plain < from {
                out.push((plain..from, None));
            }
            plain = from + m;
            let plan = if m > n { Plan::Residual(p, from..plain) } else { Plan::Generated(p, n) };
            out.push((from..plain, Some(plan)));
        }
    }
    if plain < r.end {
        out.push((plain..r.end, None));
    }
    Ok(())
}

/// Other data between two slices of a leaf is at most this long.
const GAP: usize = 1 << 20;

/// Video leaves for the largest H.264 track, if its slices can be modelled at all.
fn video(data: &[u8], cfg: &Config) -> Vec<Video> {
    let movie = repacore_mp4::parse(data);
    let size = |t: &repacore_mp4::Track| t.samples.iter().map(|s| s.len).sum::<usize>();
    let Some(t) = movie.tracks.iter().filter(|t| t.nal_prefix > 0 && &t.codec[..3] == b"avc").max_by_key(|t| size(t))
    else {
        return Vec::new();
    };
    if t.parameter_sets.len() > 255 {
        return Vec::new();
    }
    let mut nals = t.nals(data);
    nals.sort_unstable();
    nals.retain(|&(at, len)| len > 0 && matches!(data[at] & 31, 1 | 5));
    let mut out: Vec<Video> = Vec::new();
    for (at, len) in nals {
        let (start, end) = (at - t.nal_prefix, at + len);
        if len > cfg.segment {
            continue;
        }
        match out.last_mut() {
            Some(v) if start < v.range.end => continue,
            Some(v) if end - v.range.start <= cfg.segment && start - v.range.end < GAP => {
                v.nals.push(Nal { at: at - v.range.start, len });
                v.range.end = end;
            }
            last => {
                // A few bytes between two leaves go to the later one, more are not video.
                let from = last.map_or(start, |v| if start - v.range.end < GAP { v.range.end } else { start });
                let nals = vec![Nal { at: at - from, len }];
                out.push(Video { range: from..end, nals, prefix: t.nal_prefix, sets: t.parameter_sets.clone() });
            }
        }
    }
    let sets = ParameterSets::new(t.parameter_sets.iter().map(Vec::as_slice));
    let modelled = out.first().is_some_and(|v| {
        let few = &v.nals[..v.nals.len().min(8)];
        let end = few.last().map_or(0, |n| n.at + n.len);
        repacore_avc::encode(&data[v.range.clone()][..end], few, v.prefix, &sets, &mut |_| {}).stats.modelled > 0
    });
    if modelled { out } else { Vec::new() }
}

impl Builder<'_> {
    fn whole(&mut self, len: u64, plan: Plan) {
        let leaf = self.leaves.len() as u32;
        self.leaves.push(plan);
        self.piece(Piece { leaf, at: 0, len });
    }

    fn piece(&mut self, p: Piece) {
        match self.pieces.last_mut() {
            Some(l) if l.leaf == p.leaf && l.at + l.len == p.at => l.len += p.len,
            _ => self.pieces.push(p),
        }
    }

    fn segments(&mut self, r: Range<usize>, known: Option<&dyn Base>) {
        let data = self.data;
        let mut at = r.start;
        while at < r.end {
            let n = if self.cfg.parts.has("dedup") || known.is_some() {
                chunk::next(&data[at..r.end], self.cfg.chunk, self.cfg.cutting)
            } else {
                (r.end - at).min(self.cfg.block)
            };
            self.segment(at..at + n, known);
            at += n;
        }
    }

    fn segment(&mut self, r: Range<usize>, known: Option<&dyn Base>) {
        let data = self.data;
        let d = &data[r.clone()];
        self.stats.chunks += 1;
        let id = if self.cfg.parts.has("dedup") {
            let homes = &self.homes;
            let same = |i: u32| {
                let h = &homes[i as usize];
                data[h.file..h.file + h.piece.len as usize] == *d
            };
            let (id, new) = self.index.intern(hash64(d), same);
            if !new {
                self.stats.duplicate += d.len() as u64;
                return self.piece(self.homes[id as usize].piece);
            }
            Some(id)
        } else {
            None
        };
        let piece = match known.and_then(|k| k.find(d)) {
            Some(k) => {
                let leaves = &mut self.leaves;
                let leaf = *self.external.entry(k.leaf).or_insert_with(|| {
                    leaves.push(Plan::External(k.leaf, k.leaf_len));
                    leaves.len() as u32 - 1
                });
                self.stats.duplicate += d.len() as u64;
                self.stats.external += d.len() as u64;
                Piece { leaf, at: k.at, len: d.len() as u64 }
            }
            None => {
                self.stats.unique_chunks += 1;
                self.store(r.clone(), id)
            }
        };
        if id.is_some() {
            self.homes.push(Home { piece, file: r.start });
        }
        self.piece(piece);
    }

    fn store(&mut self, r: Range<usize>, id: Option<u32>) -> Piece {
        let d = &self.data[r.clone()];
        if let Some(id) =
            id.filter(|_| (self.cfg.parts.has("delta") || self.cfg.parts.has("dictionary")) && d.len() >= 1024)
        {
            let sketch = repacore_delta::sketch(d);
            let open = self.open.as_ref().map(|o| o.0);
            let base = sketch.iter().filter_map(|s| self.similar.get(s)).map(|&i| self.homes[i as usize]).find(|h| {
                // Inside the leaf being filled the block coder sees the similarity by itself.
                Some(h.piece.leaf) != open && matches!(self.leaves[h.piece.leaf as usize], Plan::Literal(_))
            });
            if let Some(h) = base {
                let b = &self.data[h.file..h.file + h.piece.len as usize];
                let alone = zstd::bulk::compress(d, 3).map_or(d.len(), |v| v.len());
                if repacore_delta::encode(b, d).len() * 2 < alone {
                    let leaf = self.leaves.len() as u32;
                    self.leaves.push(Plan::Similar { range: r, base: h.piece, base_at: h.file });
                    return Piece { leaf, at: 0, len: d.len() as u64 };
                }
            }
            for s in sketch {
                self.similar.insert(s, id);
            }
        }
        // A leaf ends when it is full or when the data changes character.
        let mut counts = [0u32; 256];
        d.iter().for_each(|&b| counts[b as usize] += 1);
        if let Some((_, len, sum)) = &self.open
            && (len + d.len() > self.cfg.block
                || (*len >= 32 << 10 && d.len() >= 1024 && differs(sum, *len, &counts, d.len())))
        {
            self.open = None;
        }
        let (leaf, len, sum) = self.open.get_or_insert_with(|| {
            self.leaves.push(Plan::Literal(Vec::new()));
            (self.leaves.len() as u32 - 1, 0, Box::new([0; 256]))
        });
        let piece = Piece { leaf: *leaf, at: *len as u64, len: d.len() as u64 };
        if let Some(s) = &mut self.segments {
            s.entry(*leaf).or_default().push((hash64(d), d.len() as u64));
        }
        *len += d.len();
        sum.iter_mut().zip(counts).for_each(|(s, c)| *s += c);
        if let Plan::Literal(ranges) = &mut self.leaves[*leaf as usize] {
            match ranges.last_mut() {
                Some(l) if l.end == r.start => l.end = r.end,
                _ => ranges.push(r),
            }
        }
        piece
    }
}

/// True when coding `new` with the statistics of `old` would waste over 1.5 bits per byte.
fn differs(old: &[u32; 256], n: usize, new: &[u32; 256], m: usize) -> bool {
    let waste: f64 = (0..256)
        .filter(|&i| new[i] > 0)
        .map(|i| {
            let p = f64::from(new[i]) / m as f64;
            let q = (f64::from(old[i]) + 0.5) / (n as f64 + 128.0);
            p * (p / q).log2()
        })
        .sum();
    waste > 1.5
}

/// A long period is a generator in name only: an ordinary coder may store it in less.
fn cheap(p: &Program, d: &[u8]) -> bool {
    let mut o = Vec::new();
    p.encode(&mut o);
    o.len() <= 64 || zstd::bulk::compress(&d[..d.len().min(1 << 20)], 3).map_or(true, |z| o.len() < z.len())
}

/// Length up to which `p` reproduces nearly all of `d`, given that it is exact for `exact` bytes.
fn tolerant(p: &Program, d: &[u8], exact: usize) -> usize {
    const WINDOW: usize = 16 << 10;
    let most = d.len().min(32 << 20);
    if exact >= most {
        return exact;
    }
    let mut g = Generator::new(p.clone());
    let (mut at, mut good, mut made) = (0, exact, Vec::new());
    while at < most {
        let n = WINDOW.min(most - at);
        made.clear();
        g.fill(n, &mut made);
        let wrong = made.iter().zip(&d[at..at + n]).filter(|(a, b)| a != b).count();
        at += n;
        if at > exact {
            if wrong * 32 > n {
                break;
            }
            good = at;
        }
    }
    good
}
