//! Content index used by every dictionary. A hash only proposes candidates: the caller compares the
//! real content, so a collision can never replace one block by another.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
pub struct Identity(u64);

impl Hasher for Identity {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("only u64 keys")
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = v;
    }
}

pub fn hash64(data: &[u8]) -> u64 {
    const K: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut h = K ^ data.len() as u64;
    let (words, rest) = data.as_chunks::<8>();
    for &w in words {
        h = (h ^ u64::from_le_bytes(w)).wrapping_mul(K);
        h ^= h >> 29;
    }
    for &b in rest {
        h = (h ^ u64::from(b)).wrapping_mul(K);
    }
    h ^= h >> 32;
    h.wrapping_mul(0xd6e8_feb8_6659_fd93) ^ h >> 17
}

const NONE: u32 = u32::MAX;

/// Assigns sequence numbers to distinct contents, in order of first appearance.
pub struct KeyIndex {
    heads: HashMap<u64, u32, BuildHasherDefault<Identity>>,
    next: Vec<u32>,
    max_indexed: usize,
}

impl KeyIndex {
    /// Beyond `max_indexed` entries new contents still get numbers but are no longer findable,
    /// which bounds memory at the price of missed duplicates.
    pub fn new(max_indexed: usize) -> Self {
        Self { heads: HashMap::default(), next: Vec::new(), max_indexed }
    }

    pub fn len(&self) -> usize {
        self.next.len()
    }

    pub fn is_empty(&self) -> bool {
        self.next.is_empty()
    }

    pub fn find(&self, hash: u64, mut same: impl FnMut(u32) -> bool) -> Option<u32> {
        let mut id = *self.heads.get(&hash)?;
        while id != NONE {
            if same(id) {
                return Some(id);
            }
            id = self.next[id as usize];
        }
        None
    }

    /// Returns the number of an identical earlier content, or a fresh one and `true`.
    pub fn intern(&mut self, hash: u64, same: impl FnMut(u32) -> bool) -> (u32, bool) {
        if let Some(id) = self.find(hash, same) {
            return (id, false);
        }
        let id = self.next.len() as u32;
        assert!(id != NONE, "more than 2^32-1 dictionary entries");
        let prev = if self.next.len() < self.max_indexed { self.heads.insert(hash, id).unwrap_or(NONE) } else { NONE };
        self.next.push(prev);
        (id, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colliding_hashes_never_merge_different_contents() {
        let items: Vec<Vec<u8>> = (0..500u32).map(|i| (i % 250).to_le_bytes().to_vec()).collect();
        let mut stored: Vec<Vec<u8>> = Vec::new();
        let mut index = KeyIndex::new(usize::MAX);
        for it in &items {
            let (id, new) = index.intern(42, |c| stored[c as usize] == *it);
            if new {
                stored.push(it.clone());
            }
            assert_eq!(stored[id as usize], *it);
        }
        assert_eq!(stored.len(), 250);
    }

    #[test]
    fn index_cap_only_loses_duplicates() {
        let mut index = KeyIndex::new(1);
        assert_eq!(index.intern(1, |_| true), (0, true));
        assert_eq!(index.intern(2, |_| true), (1, true));
        assert_eq!(index.intern(2, |_| true), (2, true));
        assert_eq!(index.intern(1, |_| true), (0, false));
    }
}
