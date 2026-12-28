//! Leaves: how a stretch of data is stored. The first byte is the kind, then the original length.

use crate::layout::{Plan, slices};
use crate::{Config, select};
use repacore_avc::ParameterSets;
use repacore_core::bytes::{Reader, put_blob, put_uv};
use repacore_core::{Limits, Result, corrupt};
use repacore_dag::Piece;
use repacore_entropy::Codec;
use repacore_math::{Generator, Program, Transform};
use std::io::{Read, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Literal = 0,
    Generated = 1,
    /// A difference against part of an earlier leaf.
    Delta = 2,
    /// Coded with part of an earlier leaf as dictionary.
    Dictionary = 3,
    /// A generator plus what it got wrong.
    Residual = 4,
    Video = 5,
    /// Held by a reference database, named by its SHA-256.
    External = 6,
}

impl Kind {
    const ALL: [Self; 7] =
        [Self::Literal, Self::Generated, Self::Delta, Self::Dictionary, Self::Residual, Self::Video, Self::External];
}

pub struct Head<'a> {
    pub kind: Kind,
    pub len: u64,
    pub body: Reader<'a>,
}

pub fn head(d: &[u8]) -> Result<Head<'_>> {
    let mut r = Reader::new(d);
    let kind = match Kind::ALL.get(r.u8()? as usize) {
        Some(&k) => k,
        None => return corrupt("unknown leaf kind"),
    };
    Ok(Head { kind, len: r.uv()?, body: r })
}

/// A coded leaf and the names of the codecs used, for statistics.
pub struct Coded {
    pub bytes: Vec<u8>,
    pub codec: String,
    pub kind: Kind,
}

fn start(kind: Kind, len: usize) -> Vec<u8> {
    let mut o = vec![kind as u8];
    put_uv(&mut o, len as u64);
    o
}

/// Transform, codec, transformed length and coded bytes.
fn put_packed(o: &mut Vec<u8>, d: &[u8], cfg: &Config) -> Result<Codec> {
    let (t, c, coded) = select::pack(d, cfg)?;
    t.encode(o);
    o.push(c as u8);
    put_uv(o, d.len() as u64);
    put_blob(o, &coded);
    Ok(c)
}

fn get_packed(r: &mut Reader, lim: &Limits) -> Result<Vec<u8>> {
    let t = Transform::decode(r)?;
    let c = Codec::from_id(r.u8()?)?;
    let len = lim.alloc(r.uv()?, "block")?;
    Ok(t.invert(c.decode(r.blob()?, len)?))
}

/// `tell` hears how many more bytes have been coded, and by what.
pub fn encode(data: &[u8], plan: &Plan, cfg: &Config, tell: &dyn Fn(&str, u64)) -> Result<Coded> {
    let cfg = &cfg.now();
    let mut told = 0;
    let coded = code(data, plan, cfg, &mut |name, n| {
        told += n;
        tell(name, n);
    })?;
    if coded.kind != Kind::External {
        tell(&coded.codec, head(&coded.bytes)?.len.saturating_sub(told));
    }
    Ok(coded)
}

fn code(data: &[u8], plan: &Plan, cfg: &Config, tell: &mut dyn FnMut(&str, u64)) -> Result<Coded> {
    Ok(match plan {
        Plan::Literal(ranges) => literal(&slices(data, ranges), cfg)?,
        Plan::Generated(p, len) => {
            let mut o = start(Kind::Generated, *len);
            p.encode(&mut o);
            Coded { bytes: o, codec: "generator".into(), kind: Kind::Generated }
        }
        Plan::Residual(p, range) => {
            let d = &data[range.clone()];
            let mut made = Vec::with_capacity(d.len());
            Generator::new(p.clone()).fill(d.len(), &mut made);
            let mut o = start(Kind::Residual, d.len());
            p.encode(&mut o);
            let c = put_packed(&mut o, &repacore_delta::encode(&made, d), cfg)?;
            Coded { bytes: o, codec: format!("generator + {c:?}"), kind: Kind::Residual }
        }
        Plan::Similar { range, base, base_at } => {
            let (d, b) = (&data[range.clone()], &data[*base_at..*base_at + base.len as usize]);
            let mut best = literal(d, cfg)?;
            let mut consider = |kind: Kind, body: &dyn Fn(&mut Vec<u8>) -> Result<String>| -> Result<()> {
                let mut o = start(kind, d.len());
                put_uv(&mut o, base.leaf.into());
                put_uv(&mut o, base.at);
                put_uv(&mut o, base.len);
                let codec = body(&mut o)?;
                if o.len() < best.bytes.len() {
                    best = Coded { bytes: o, codec, kind };
                }
                Ok(())
            };
            if cfg.parts.has("delta") {
                consider(Kind::Delta, &|o| {
                    Ok(format!("delta + {:?}", put_packed(o, &repacore_delta::encode(b, d), cfg)?))
                })?;
            }
            if cfg.parts.has("dictionary") {
                consider(Kind::Dictionary, &|o| {
                    // As a prefix the base is always plain data, whatever its first bytes look like.
                    let mut e = zstd::Encoder::with_ref_prefix(Vec::new(), 19, b)?;
                    e.set_pledged_src_size(Some(d.len() as u64))?;
                    e.write_all(d)?;
                    o.extend(e.finish()?);
                    Ok("zstd dictionary".into())
                })?;
            }
            best
        }
        Plan::Video(v) => {
            let d = &data[v.range.clone()];
            if !cfg.parts.has("video") {
                return literal(d, cfg);
            }
            let sets = ParameterSets::new(v.sets.iter().map(Vec::as_slice));
            let e = repacore_avc::encode(d, &v.nals, v.prefix, &sets, &mut |n| tell("cabac model", n));
            if e.stats.modelled_bytes < d.len() as u64 / 20 {
                return literal(d, cfg);
            }
            let mut o = start(Kind::Video, d.len());
            o.extend([v.prefix as u8, v.sets.len() as u8]);
            v.sets.iter().for_each(|s| put_blob(&mut o, s));
            put_packed(&mut o, &e.plan, cfg)?;
            let c = put_packed(&mut o, &e.rest, cfg)?;
            o.extend(&e.bins);
            Coded { bytes: o, codec: format!("cabac model + {c:?}"), kind: Kind::Video }
        }
        Plan::External(sha, len) => {
            Coded { bytes: external(sha, *len), codec: "reference database".into(), kind: Kind::External }
        }
    })
}

fn literal(d: &[u8], cfg: &Config) -> Result<Coded> {
    let mut o = start(Kind::Literal, d.len());
    let c = put_packed(&mut o, d, cfg)?;
    Ok(Coded { bytes: o, codec: format!("{c:?}").to_lowercase(), kind: Kind::Literal })
}

/// A leaf that only names one held by a reference database.
pub fn external(sha: &[u8; 32], len: u64) -> Vec<u8> {
    let mut o = start(Kind::External, len as usize);
    o.extend(sha);
    o
}

/// Decodes a leaf that depends on nothing else, as reference databases store them.
pub fn decode_alone(d: &[u8], lim: &Limits) -> Result<Vec<u8>> {
    let h = head(d)?;
    if !matches!(h.kind, Kind::Literal | Kind::Video) {
        return corrupt("leaf depends on other data");
    }
    decode(h, &[], &|_| corrupt("nested reference"), lim)
}

/// The part of an earlier leaf that a leaf is based on.
pub fn base(h: &Head) -> Result<Option<Piece>> {
    if !matches!(h.kind, Kind::Delta | Kind::Dictionary) {
        return Ok(None);
    }
    let mut r = Reader::new(h.body.peek());
    let leaf = u32::try_from(r.uv()?).or_else(|_| corrupt("base leaf"))?;
    Ok(Some(Piece { leaf, at: r.uv()?, len: r.uv()? }))
}

pub fn program(h: &Head) -> Result<Program> {
    Program::decode(&mut Reader::new(h.body.peek()))
}

/// Restores a leaf other than `Generated`, which is produced piecewise by the caller. `base` holds
/// the bytes named by [`base`], `external` fetches from the reference database.
pub fn decode(h: Head, base: &[u8], external: crate::External, lim: &Limits) -> Result<Vec<u8>> {
    let len = lim.alloc(h.len, "leaf")?;
    let mut r = h.body;
    let out = match h.kind {
        Kind::Literal => get_packed(&mut r, lim)?,
        Kind::Generated => return corrupt("generated leaf used as data"),
        Kind::Delta | Kind::Dictionary => {
            for _ in 0..3 {
                r.uv()?;
            }
            if h.kind == Kind::Delta {
                repacore_delta::decode(base, &get_packed(&mut r, lim)?, len)?
            } else {
                let mut o = Vec::with_capacity(len);
                let d = zstd::Decoder::with_ref_prefix(r.take(r.remaining())?, base)?;
                d.take(len as u64 + 1).read_to_end(&mut o)?;
                o
            }
        }
        Kind::Residual => {
            let p = Program::decode(&mut r)?;
            let mut made = Vec::with_capacity(len);
            Generator::new(p).fill(len, &mut made);
            repacore_delta::decode(&made, &get_packed(&mut r, lim)?, len)?
        }
        Kind::Video => {
            let (prefix, count) = (r.u8()? as usize, r.u8()?);
            if !(1..=4).contains(&prefix) {
                return corrupt("length prefix");
            }
            let sets = (0..count).map(|_| r.blob()).collect::<Result<Vec<_>>>()?;
            let sets = ParameterSets::new(sets.into_iter());
            lim.alloc(repacore_avc::memory(len, &sets), "video model")?;
            let (plan, rest) = (get_packed(&mut r, lim)?, get_packed(&mut r, lim)?);
            repacore_avc::decode(&plan, &rest, r.take(r.remaining())?, prefix, &sets, len)?
        }
        Kind::External => external(&r.array()?)?,
    };
    if out.len() == len { Ok(out) } else { corrupt("leaf has the wrong length") }
}
