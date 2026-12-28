//! ISO base media file format, read-only. The parser never changes or drops anything: it only
//! reports where things are, so unknown boxes stay in the file bytes untouched. Damaged files
//! yield whatever could be understood.

/// A box: absolute offset of its header, and of its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Atom {
    pub kind: [u8; 4],
    pub depth: u8,
    pub start: usize,
    pub body: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Track {
    pub id: u32,
    pub handler: [u8; 4],
    /// Sample entry type, such as `avc1` or `mp4a`.
    pub codec: [u8; 4],
    pub width: u16,
    pub height: u16,
    pub timescale: u32,
    pub duration: u64,
    /// Bytes of the length prefix of each NAL unit (0 if this is not length-prefixed H.264 or HEVC).
    pub nal_prefix: usize,
    /// SPS and PPS from the decoder configuration.
    pub parameter_sets: Vec<Vec<u8>>,
    pub samples: Vec<Sample>,
    /// Number of sync samples; `None` means all of them.
    pub key_frames: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub at: usize,
    pub len: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Movie {
    pub atoms: Vec<Atom>,
    pub tracks: Vec<Track>,
    pub fragmented: bool,
}

const CONTAINERS: [&[u8; 4]; 10] =
    [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"moof", b"traf", b"mvex", b"edts", b"dinf"];
const MAX_ATOMS: usize = 1 << 20;

fn be(d: &[u8], at: usize, n: usize) -> Option<u64> {
    Some(d.get(at..at.checked_add(n)?)?.iter().fold(0, |v, &b| v << 8 | u64::from(b)))
}

fn atoms(d: &[u8]) -> Vec<Atom> {
    let mut out: Vec<Atom> = Vec::new();
    // Containers still being read, as end offsets.
    let mut open: Vec<usize> = Vec::new();
    let mut at = 0;
    while at < d.len() && out.len() < MAX_ATOMS {
        while open.last().is_some_and(|&e| at >= e) {
            open.pop();
        }
        let limit = open.last().copied().unwrap_or(d.len());
        let header = || {
            let size = be(d, at, 4)?;
            let kind: [u8; 4] = d.get(at + 4..at + 8)?.try_into().ok()?;
            let (size, head) = match size {
                0 => ((limit - at) as u64, 8),
                1 => (be(d, at + 8, 8)?, 16),
                s => (s, 8),
            };
            let end = at.checked_add(usize::try_from(size).ok()?)?;
            (size >= head && end <= limit).then_some((kind, at + head as usize, end))
        };
        let Some((kind, body, end)) = header() else {
            // Not a box: give up on this level only.
            if open.is_empty() {
                break;
            }
            at = limit;
            continue;
        };
        out.push(Atom { kind, depth: open.len() as u8, start: at, body, end });
        if CONTAINERS.contains(&&kind) && open.len() < 16 {
            open.push(end);
            at = body;
        } else {
            at = end;
        }
    }
    out
}

/// Offsets into one track's sample tables.
#[derive(Default)]
struct Tables {
    sizes: Option<usize>,
    chunks: Option<(usize, usize)>,
    runs: Option<usize>,
}

pub fn parse(d: &[u8]) -> Movie {
    let mut m = Movie { atoms: atoms(d), ..Movie::default() };
    let mut tables = Tables::default();
    let mut defaults: Vec<(u32, u64)> = Vec::new();
    let mut fragment = Fragment::default();
    for i in 0..m.atoms.len() {
        let a = m.atoms[i].clone();
        // A table that claims to be longer than its box is cut there.
        let b = &d[a.body..a.end];
        let full = |at: usize, n: usize| be(b, at, n).unwrap_or(0);
        let wide = usize::from(b.first() == Some(&1));
        if &a.kind == b"trak" {
            finish(d, &mut m.tracks, &mut tables);
            m.tracks.push(Track::default());
        }
        if let Some(t) = m.tracks.last_mut() {
            match &a.kind {
                b"tkhd" if t.id == 0 => t.id = full(12 + 8 * wide, 4) as u32,
                b"mdhd" => {
                    t.timescale = full(12 + 8 * wide, 4) as u32;
                    t.duration = full(16 + 8 * wide, 4 + 4 * wide);
                }
                b"hdlr" if t.handler == [0; 4] => t.handler = (full(8, 4) as u32).to_be_bytes(),
                b"stsd" => sample_entry(b, t),
                b"stsz" => tables.sizes = Some(a.body),
                b"stco" => tables.chunks = Some((a.body, 4)),
                b"co64" => tables.chunks = Some((a.body, 8)),
                b"stsc" => tables.runs = Some(a.body),
                b"stss" => t.key_frames = Some(full(4, 4) as usize),
                _ => {}
            }
        }
        match &a.kind {
            b"trex" => defaults.push((full(4, 4) as u32, full(16, 4))),
            b"moof" => {
                finish(d, &mut m.tracks, &mut tables);
                m.fragmented = true;
                fragment = Fragment { moof: a.start, ..Fragment::default() };
            }
            b"tfhd" => fragment.header(b, &defaults),
            b"trun" => fragment.run(b, d.len(), &mut m.tracks),
            _ => {}
        }
    }
    finish(d, &mut m.tracks, &mut tables);
    m
}

#[derive(Default)]
struct Fragment {
    moof: usize,
    track: u32,
    base: usize,
    size: u64,
    next: usize,
}

impl Fragment {
    fn header(&mut self, b: &[u8], defaults: &[(u32, u64)]) {
        let flags = be(b, 0, 4).unwrap_or(0);
        self.track = be(b, 4, 4).unwrap_or(0) as u32;
        self.base = self.moof;
        self.size = defaults.iter().find(|d| d.0 == self.track).map_or(0, |d| d.1);
        let mut at = 8;
        for (flag, n) in [(1, 8), (2, 4), (8, 4), (16, 4)] {
            if flags & flag != 0 {
                let v = be(b, at, n).unwrap_or(0);
                match flag {
                    1 => self.base = v as usize,
                    16 => self.size = v,
                    _ => {}
                }
                at += n;
            }
        }
        self.next = self.base;
    }

    fn run(&mut self, b: &[u8], len: usize, tracks: &mut [Track]) {
        let Some(t) = tracks.iter_mut().find(|t| t.id == self.track) else { return };
        let flags = be(b, 0, 4).unwrap_or(0);
        let count = be(b, 4, 4).unwrap_or(0) as usize;
        let mut at = 8;
        if flags & 1 != 0 {
            let offset = be(b, at, 4).unwrap_or(0) as u32 as i32;
            self.next = self.base.saturating_add_signed(offset as isize);
            at += 4;
        }
        if flags & 4 != 0 {
            at += 4;
        }
        let field = |f: u64| if flags & f != 0 { 4 } else { 0 };
        let entry = field(0x100) + field(0x200) + field(0x400) + field(0x800);
        for i in 0..count {
            let size = if flags & 0x200 != 0 { be(b, at + i * entry + field(0x100), 4) } else { Some(self.size) };
            let Some(size) = size.map(|s| s as usize).filter(|&s| s > 0) else { return };
            let Some(end) = self.next.checked_add(size).filter(|&e| e <= len) else { return };
            if t.samples.len() >= len {
                return;
            }
            t.samples.push(Sample { at: self.next, len: size });
            self.next = end;
        }
    }
}

fn sample_entry(b: &[u8], t: &mut Track) {
    let (Some(size), Some(kind)) = (be(b, 8, 4), be(b, 12, 4)) else { return };
    t.codec = (kind as u32).to_be_bytes();
    let Some(entry) = b.get(8..8usize.saturating_add(size as usize).min(b.len())) else { return };
    if &t.handler != b"vide" {
        return;
    }
    t.width = be(entry, 32, 2).unwrap_or(0) as u16;
    t.height = be(entry, 34, 2).unwrap_or(0) as u16;
    let mut at = 86;
    while let (Some(n), Some(kind)) = (be(entry, at, 4), be(entry, at + 4, 4)) {
        let Some(c) = entry.get(at + 8..at.saturating_add(n as usize)) else { return };
        if (kind as u32).to_be_bytes() == *b"avcC" && c.len() > 6 {
            t.nal_prefix = (c[4] & 3) as usize + 1;
            let mut p = 6;
            let mut left = c[5] & 31;
            let mut pps_next = true;
            while left > 0 || pps_next {
                if left == 0 {
                    pps_next = false;
                    left = c.get(p).copied().unwrap_or(0);
                    p += 1;
                    continue;
                }
                let Some(n) = be(c, p, 2) else { return };
                let Some(set) = c.get(p + 2..p + 2 + n as usize) else { return };
                t.parameter_sets.push(set.to_vec());
                p += 2 + n as usize;
                left -= 1;
            }
        }
        at += (n as usize).max(8);
    }
}

/// Combines sample sizes, chunk offsets and samples per chunk into sample positions.
fn finish(d: &[u8], tracks: &mut [Track], tables: &mut Tables) {
    let t = std::mem::take(tables);
    let (Some(track), Some(sizes), Some((chunks, wide)), Some(runs)) = (tracks.last_mut(), t.sizes, t.chunks, t.runs)
    else {
        return;
    };
    let get = |at: usize, n: usize| be(d, at, n).unwrap_or(0) as usize;
    let (fixed, total) = (get(sizes + 4, 4), get(sizes + 8, 4));
    let (chunk_count, run_count) = (get(chunks + 4, 4), get(runs + 4, 4));
    let mut n = 0;
    let mut run = 0;
    for c in 0..chunk_count.min(d.len() / wide) {
        while run + 1 < run_count && get(runs + 8 + (run + 1) * 12, 4) <= c + 1 {
            run += 1;
        }
        let mut at = get(chunks + 8 + c * wide, wide);
        for _ in 0..get(runs + 8 + run * 12 + 4, 4) {
            if n == total || track.samples.len() >= d.len() {
                return;
            }
            let size = if fixed > 0 { Some(fixed as u64) } else { be(d, sizes + 12 + n * 4, 4) };
            let Some(len) = size.map(|s| s as usize) else { return };
            let Some(end) = at.checked_add(len).filter(|&e| e <= d.len()) else { return };
            track.samples.push(Sample { at, len });
            at = end;
            n += 1;
        }
    }
}

impl Track {
    /// NAL units of all samples in file order, as (offset, length) without the length prefix.
    pub fn nals(&self, d: &[u8]) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        if self.nal_prefix == 0 {
            return out;
        }
        let mut samples = self.samples.clone();
        samples.sort_unstable_by_key(|s| s.at);
        let mut done = 0;
        for s in samples {
            let (mut at, end) = (s.at, s.at + s.len);
            // Samples that share bytes would be listed again and again.
            if at < done {
                continue;
            }
            done = end;
            while at + self.nal_prefix < end {
                let Some(n) = be(d, at, self.nal_prefix) else { break };
                at += self.nal_prefix;
                let Some(next) = at.checked_add(n as usize).filter(|&e| e <= end && n > 0) else { break };
                out.push((at, n as usize));
                at = next;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes(), kind.as_slice(), body].concat()
    }

    fn words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|w| w.to_be_bytes()).collect()
    }

    fn sample_file() -> Vec<u8> {
        let mdat = atom(b"mdat", b"\0\0\0\x02ab\0\0\0\x01cXYZ\0\0\0\x03def");
        let table = |k, v: &[u32]| atom(k, &words(v));
        let stbl = [
            table(b"stsz", &[0, 0, 3, 11, 3, 7]),
            table(b"stco", &[0, 2, 8, 22]),
            table(b"stsc", &[0, 2, 1, 2, 1, 2, 1, 1]),
        ]
        .concat();
        let trak = atom(b"trak", &atom(b"mdia", &atom(b"minf", &atom(b"stbl", &stbl))));
        [mdat, atom(b"what", b"unknown"), atom(b"moov", &trak)].concat()
    }

    #[test]
    fn samples_and_unknown_boxes_are_located() {
        let f = sample_file();
        let mut m = parse(&f);
        assert!(m.atoms.iter().any(|a| &a.kind == b"what"));
        let t = &mut m.tracks[0];
        assert_eq!(t.samples, [Sample { at: 8, len: 11 }, Sample { at: 19, len: 3 }, Sample { at: 22, len: 7 }]);
        t.nal_prefix = 4;
        assert_eq!(t.nals(&f), [(12, 2), (18, 1), (26, 3)]);
    }

    #[test]
    fn fragments_are_followed() {
        let tfhd = atom(b"tfhd", &words(&[0x2_0000, 1]));
        let trun = |offset| atom(b"trun", &words(&[0x201, 2, offset, 2, 3]));
        let moof = |o| atom(b"moof", &atom(b"traf", &[tfhd.clone(), trun(o)].concat()));
        let head = atom(b"moov", &atom(b"trak", &atom(b"tkhd", &words(&[0, 0, 0, 1]))));
        let size = moof(0).len() as u32;
        let f = [head.clone(), moof(size + 8), atom(b"mdat", b"abcde")].concat();
        let m = parse(&f);
        let base = head.len() + size as usize + 8;
        assert!(m.fragmented);
        assert_eq!(m.tracks[0].samples, [Sample { at: base, len: 2 }, Sample { at: base + 2, len: 3 }]);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3000))]
        #[test]
        fn damage_never_panics(edits in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..12), cut in any::<prop::sample::Index>()) {
            let mut f = sample_file();
            for (i, v) in edits {
                let i = i.index(f.len());
                f[i] = v;
            }
            f.truncate(cut.index(f.len()) + 1);
            for mut t in parse(&f).tracks {
                t.nal_prefix = 4;
                for (at, n) in t.nals(&f) {
                    prop_assert!(at + n <= f.len());
                }
            }
        }
    }

    #[test]
    fn tables_cannot_claim_more_samples_than_bytes() {
        let words = |w: &[u32]| w.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
        // Four billion samples whose sizes lie outside the file, in one chunk.
        let table = [
            atom(b"stsz", &words(&[0, 0, u32::MAX])),
            atom(b"stco", &words(&[0, 1, 8])),
            atom(b"stsc", &words(&[0, 1, 1, u32::MAX, 1])),
        ]
        .concat();
        let d = atom(b"moov", &atom(b"trak", &atom(b"mdia", &atom(b"minf", &atom(b"stbl", &table)))));
        let run = atom(b"trun", &words(&[1, 1 << 30, 0]));
        let moof = atom(b"moof", &atom(b"traf", &[atom(b"tfhd", &words(&[16, 0, 1])), run.repeat(50)].concat()));
        for d in [d.clone(), [d, moof].concat()] {
            assert!(parse(&d).tracks[0].samples.len() <= d.len());
        }
    }
}
