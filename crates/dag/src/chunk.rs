//! Cutting data into segments.

use repacore_delta::gear;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cutting {
    /// Equal pieces. Cheap, but one inserted byte shifts every later piece.
    Fixed,
    /// FastCDC: boundaries depend on content, with normalised piece lengths.
    FastCdc,
}

static GEAR: [u64; 256] = {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = gear(i as u8);
        i += 1;
    }
    t
};

/// Length of the first segment of `d`. `average` must be a power of two of at least 64.
pub fn next(d: &[u8], average: usize, how: Cutting) -> usize {
    let (least, most) = (average / 4, average * 4);
    if how == Cutting::Fixed || d.len() <= least {
        return d.len().min(average);
    }
    let bits = average.trailing_zeros();
    // Harder to cut before the average length, easier after it. The high bits of the gear hash
    // depend on the last 64 bytes.
    let (hard, easy) = (!0u64 << (64 - bits - 2), !0u64 << (64 - bits + 2));
    let mut h = 0u64;
    let end = d.len().min(most);
    for (i, &b) in d[..end].iter().enumerate().skip(least) {
        h = (h << 1).wrapping_add(GEAR[b as usize]);
        if h & if i < average { hard } else { easy } == 0 {
            return i + 1;
        }
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cuts(d: &[u8]) -> Vec<&[u8]> {
        let (mut at, mut out) = (0, Vec::new());
        while at < d.len() {
            let n = next(&d[at..], 1024, Cutting::FastCdc);
            assert!(n > 0 && n <= 4096);
            out.push(&d[at..at + n]);
            at += n;
        }
        out
    }

    #[test]
    fn an_insertion_changes_few_segments() {
        let d: Vec<u8> = (0..200_000u64).map(|i| gear((i ^ i >> 8) as u8).rotate_left((i / 77) as u32) as u8).collect();
        let mut e = d.clone();
        e.splice(90_000..90_000, *b"inserted");
        let (a, b) = (cuts(&d), cuts(&e));
        assert_eq!(a.concat(), d);
        let shared = b.iter().filter(|c| a.contains(c)).count();
        assert!(shared + 6 > b.len(), "{shared} of {}", b.len());
        assert!((60..600).contains(&a.len()), "{}", a.len());
    }
}
