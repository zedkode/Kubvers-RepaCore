//! Chooses transform and entropy coder for a block by trying them.

use crate::Config;
use repacore_core::Result;
use repacore_entropy::{Codec, entropy};
use repacore_math::Transform;

const SAMPLE: usize = 128 << 10;

/// Three stretches from the start, middle and end.
fn sample(d: &[u8]) -> Vec<u8> {
    if d.len() <= SAMPLE * 3 / 2 {
        return d.to_vec();
    }
    let part = SAMPLE / 3;
    [0, (d.len() - part) / 2, d.len() - part].iter().flat_map(|&at| &d[at..at + part]).copied().collect()
}

/// Returns the smallest result found; `Raw` when nothing helps.
pub fn pack(d: &[u8], cfg: &Config) -> Result<(Transform, Codec, Vec<u8>)> {
    let raw = |d: &[u8]| (Transform::Identity, Codec::Raw, d.to_vec());
    let p = cfg.parts;
    let codecs: Vec<Codec> = Codec::ALL.into_iter().filter(|&c| c != Codec::Raw && p.codec(c)).collect();
    if d.len() < 8 || codecs.is_empty() {
        return Ok(raw(d));
    }
    let probe = sample(d);
    let mut transforms = vec![Transform::Identity];
    // Media and archives look like noise: do not spend minutes to learn that.
    if entropy(&probe) > 7.9 {
        let strongest = [Codec::Cm, Codec::Lzma, Codec::Zstd].into_iter().find(|&c| p.codec(c));
        let gain = match strongest {
            Some(c) => c.encode(&probe)?.len() < probe.len() - probe.len() / 400,
            None => false,
        };
        let shaped = if p.has("transforms") { Transform::candidates(d, 1) } else { Vec::new() };
        if !gain && shaped.is_empty() {
            return Ok(raw(d));
        }
        transforms.extend(shaped);
    } else if p.has("transforms") {
        transforms.extend(Transform::candidates(d, 2));
    }
    let mut trials: Vec<(usize, Transform, Codec)> = Vec::new();
    for &t in &transforms {
        let shaped = t.apply(&probe);
        for &c in &codecs {
            trials.push((c.encode(&shaped)?.len(), t, c));
        }
    }
    trials.sort_by_key(|t| t.0);
    let mut finalists: Vec<_> = trials.iter().map(|&(_, t, c)| (t, c)).collect();
    if probe.len() == d.len() {
        finalists.truncate(1);
    } else {
        finalists.truncate(cfg.finalists);
        // The sample cannot show repetition over long distances, which is what these two are for.
        let far = [Codec::Lzma, Codec::Zstd].into_iter().find(|&c| p.codec(c)).map(|c| (Transform::Identity, c));
        finalists.extend(far.filter(|f| !finalists.contains(f)));
    }
    let mut best = raw(d);
    for (t, c) in finalists {
        let coded = c.encode(&t.apply(d))?;
        if coded.len() < best.2.len() {
            best = (t, c, coded);
        }
    }
    Ok(best)
}
