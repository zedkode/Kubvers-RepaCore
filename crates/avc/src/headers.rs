//! Parameter sets and slice headers, as far as entropy decoding depends on them.

use repacore_core::bits::BitReader;
use repacore_core::{Error, Result, corrupt};

fn unsupported<T>(what: &str) -> Result<T> {
    Err(Error::Unsupported(what.into()))
}

fn ue(r: &mut BitReader) -> Result<u32> {
    let mut zeros = 0;
    while !r.bit()? {
        zeros += 1;
        if zeros > 31 {
            return corrupt("Exp-Golomb code");
        }
    }
    // No element read here comes near this; the bound keeps all later sums in range.
    if zeros > 29 {
        return corrupt("Exp-Golomb value");
    }
    Ok((1u32 << zeros) - 1 + r.get(zeros)? as u32)
}

fn se(r: &mut BitReader) -> Result<i32> {
    let v = i64::from(ue(r)?);
    Ok(if v & 1 == 1 { (v + 1) / 2 } else { -(v / 2) } as i32)
}

fn scaling_list(r: &mut BitReader, size: usize) -> Result<()> {
    let (mut last, mut next) = (8, 8);
    for _ in 0..size {
        if next != 0 {
            next = (last + se(r)? % 256 + 256) % 256;
        }
        last = if next == 0 { last } else { next };
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Sps {
    pub id: u32,
    pub mb_width: usize,
    pub mb_height: usize,
    frame_num_bits: u32,
    poc_type: u32,
    poc_bits: u32,
    delta_always_zero: bool,
    pub direct_8x8: bool,
}

impl Sps {
    /// `nal` starts with the NAL header byte.
    pub fn parse(nal: &[u8]) -> Result<Self> {
        let rbsp = unescape(nal);
        let mut r = BitReader::new(rbsp.get(1..).unwrap_or(&[]));
        let profile = r.get(8)?;
        r.get(16)?;
        let id = ue(&mut r)?;
        if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
            if ue(&mut r)? != 1 || ue(&mut r)? != 0 || ue(&mut r)? != 0 {
                return unsupported("only 4:2:0 with 8 bits per sample");
            }
            r.bit()?;
            if r.bit()? {
                for i in 0..8 {
                    if r.bit()? {
                        scaling_list(&mut r, if i < 6 { 16 } else { 64 })?;
                    }
                }
            }
        }
        let frame_num_bits = ue(&mut r)? + 4;
        let poc_type = ue(&mut r)?;
        let (mut poc_bits, mut delta_always_zero) = (0, false);
        match poc_type {
            0 => poc_bits = ue(&mut r)? + 4,
            1 => {
                delta_always_zero = r.bit()?;
                se(&mut r)?;
                se(&mut r)?;
                for _ in 0..ue(&mut r)?.min(255) {
                    se(&mut r)?;
                }
            }
            _ => {}
        }
        ue(&mut r)?;
        r.bit()?;
        let (w, h) = (ue(&mut r)? as usize + 1, ue(&mut r)? as usize + 1);
        if !r.bit()? {
            return unsupported("interlaced video");
        }
        // 139264 macroblocks is the largest frame of level 6.2.
        if frame_num_bits > 16 || poc_bits > 16 || w > 1056 || h > 1056 || w * h > 139_264 {
            return corrupt("sequence parameter set");
        }
        let direct_8x8 = r.bit()?;
        Ok(Self { id, mb_width: w, mb_height: h, frame_num_bits, poc_type, poc_bits, delta_always_zero, direct_8x8 })
    }
}

#[derive(Debug, Clone)]
pub struct Pps {
    pub id: u32,
    pub sps: u32,
    pub cabac: bool,
    bottom_present: bool,
    refs: [u32; 2],
    weighted: bool,
    weighted_bi: u32,
    qp: i32,
    deblocking_control: bool,
    redundant: bool,
    pub transform_8x8: bool,
}

impl Pps {
    pub fn parse(nal: &[u8]) -> Result<Self> {
        let rbsp = unescape(nal);
        let body = rbsp.get(1..).unwrap_or(&[]);
        let stop = body.iter().rposition(|&b| b != 0).map_or(0, |i| i * 8 + 7 - body[i].trailing_zeros() as usize);
        let mut r = BitReader::new(body);
        let (id, sps, cabac, bottom_present) = (ue(&mut r)?, ue(&mut r)?, r.bit()?, r.bit()?);
        if ue(&mut r)? != 0 {
            return unsupported("slice groups");
        }
        let refs = [ue(&mut r)? + 1, ue(&mut r)? + 1];
        let (weighted, weighted_bi) = (r.bit()?, r.get(2)? as u32);
        let qp = 26 + se(&mut r)?.clamp(-26, 25);
        se(&mut r)?;
        se(&mut r)?;
        let deblocking_control = r.bit()?;
        r.bit()?;
        let redundant = r.bit()?;
        let transform_8x8 = (r.bit_pos() as usize) < stop && r.bit()?;
        Ok(Self {
            id,
            sps,
            cabac,
            bottom_present,
            refs,
            weighted,
            weighted_bi,
            qp,
            deblocking_control,
            redundant,
            transform_8x8,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliceKind {
    P = 0,
    B = 1,
    I = 2,
}

#[derive(Debug, Clone)]
pub struct Header {
    pub first_mb: usize,
    pub kind: SliceKind,
    pub refs: [u32; 2],
    /// Column of the context initialisation table.
    pub init: usize,
    pub qp: i32,
    pub mb_width: usize,
    pub mbs: usize,
    pub direct_8x8: bool,
    pub transform_8x8: bool,
    /// RBSP bytes before the arithmetic-coded data, alignment bits included.
    pub bytes: usize,
}

#[derive(Default)]
pub struct ParameterSets {
    sps: Vec<Sps>,
    pps: Vec<Pps>,
}

impl ParameterSets {
    /// Unusable sets are skipped: slices that need them stay raw.
    pub fn new<'a>(nals: impl Iterator<Item = &'a [u8]>) -> Self {
        let mut s = Self::default();
        for n in nals {
            match n.first().map(|b| b & 31) {
                Some(7) => s.sps.extend(Sps::parse(n)),
                Some(8) => s.pps.extend(Pps::parse(n)),
                _ => {}
            }
        }
        s
    }

    /// Macroblocks of the largest picture.
    pub fn largest(&self) -> usize {
        self.sps.iter().map(|s| s.mb_width * s.mb_height).max().unwrap_or(0)
    }

    /// `rbsp` starts with the NAL header byte.
    pub fn slice_header(&self, rbsp: &[u8]) -> Result<Header> {
        let first = *rbsp.first().ok_or_else(|| Error::Truncated("slice".into()))?;
        let (ref_idc, idr) = (first >> 5 & 3, first & 31 == 5);
        let mut r = BitReader::new(&rbsp[1..]);
        let r = &mut r;
        let first_mb = ue(r)? as usize;
        let kind = match ue(r)? % 5 {
            0 => SliceKind::P,
            1 => SliceKind::B,
            2 => SliceKind::I,
            _ => return unsupported("switching slices"),
        };
        let id = ue(r)?;
        let pps = self.pps.iter().find(|p| p.id == id).map_or_else(|| unsupported("unknown picture parameters"), Ok)?;
        let sps =
            self.sps.iter().find(|s| s.id == pps.sps).map_or_else(|| unsupported("unknown sequence parameters"), Ok)?;
        if !pps.cabac {
            return unsupported("CAVLC slices");
        }
        r.get(sps.frame_num_bits)?;
        if idr {
            ue(r)?;
        }
        if sps.poc_type == 0 {
            r.get(sps.poc_bits)?;
            if pps.bottom_present {
                se(r)?;
            }
        } else if sps.poc_type == 1 && !sps.delta_always_zero {
            se(r)?;
            if pps.bottom_present {
                se(r)?;
            }
        }
        if pps.redundant {
            ue(r)?;
        }
        if kind == SliceKind::B {
            r.bit()?;
        }
        let mut refs = pps.refs;
        let lists = match kind {
            SliceKind::I => 0,
            SliceKind::P => 1,
            SliceKind::B => 2,
        };
        if lists > 0 && r.bit()? {
            for n in &mut refs[..lists] {
                *n = ue(r)? + 1;
            }
        }
        if refs.iter().any(|&n| n > 32) {
            return corrupt("reference count");
        }
        for _ in 0..lists {
            if r.bit()? {
                while ue(r)? != 3 {
                    ue(r)?;
                }
            }
        }
        if (pps.weighted && lists == 1) || (pps.weighted_bi == 1 && lists == 2) {
            ue(r)?;
            ue(r)?;
            for n in &refs[..lists] {
                for _ in 0..*n {
                    for values in [2, 4] {
                        if r.bit()? {
                            for _ in 0..values {
                                se(r)?;
                            }
                        }
                    }
                }
            }
        }
        if ref_idc != 0 {
            if idr {
                r.get(2)?;
            } else if r.bit()? {
                loop {
                    match ue(r)? {
                        0 => break,
                        3 => {
                            ue(r)?;
                            ue(r)?;
                        }
                        1 | 2 | 4 | 6 => {
                            ue(r)?;
                        }
                        _ => {}
                    }
                }
            }
        }
        let init = if lists > 0 { ue(r)? as usize + 1 } else { 0 };
        if init > 3 {
            return corrupt("cabac_init_idc");
        }
        let qp = pps.qp + se(r)?;
        if pps.deblocking_control && ue(r)? != 1 {
            se(r)?;
            se(r)?;
        }
        let mbs = sps.mb_width * sps.mb_height;
        if first_mb >= mbs || !(0..=51).contains(&qp) {
            return corrupt("slice header");
        }
        Ok(Header {
            first_mb,
            kind,
            refs,
            init,
            qp,
            mb_width: sps.mb_width,
            mbs,
            direct_8x8: sps.direct_8x8,
            transform_8x8: pps.transform_8x8,
            bytes: 1 + (r.bit_pos() as usize).div_ceil(8),
        })
    }
}

/// Removes emulation prevention bytes.
pub fn unescape(nal: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for &b in nal {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        o.push(b);
    }
    o
}

pub fn escape(rbsp: &[u8], o: &mut Vec<u8>) {
    let mut zeros = 0;
    for &b in rbsp {
        if zeros >= 2 && b <= 3 {
            o.push(3);
            zeros = 0;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        o.push(b);
    }
    if zeros > 0 {
        o.push(3);
    }
}
