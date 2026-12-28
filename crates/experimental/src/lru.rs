//! Which decoded leaves stay in memory. The decoder works with it, and the encoder predicts with it
//! how often leaves would have to be decoded again.

use std::collections::{BTreeMap, HashMap};

/// Work a decoder accepts per byte it has produced, in bytes decoded.
pub const WORK: u64 = 256;

#[derive(Default)]
pub struct Lru {
    pub clock: u64,
    /// Bytes of all leaves held.
    pub held: u64,
    /// Time of last use and length.
    leaves: HashMap<u32, (u64, u64)>,
    ages: BTreeMap<u64, u32>,
}

impl Lru {
    /// Marks a leaf as used now; false if it is not here.
    pub fn touch(&mut self, leaf: u32) -> bool {
        let Some(l) = self.leaves.get_mut(&leaf) else { return false };
        self.ages.remove(&l.0);
        self.clock += 1;
        l.0 = self.clock;
        self.ages.insert(self.clock, leaf);
        true
    }

    pub fn insert(&mut self, leaf: u32, len: u64) {
        self.clock += 1;
        self.held += len;
        self.leaves.insert(leaf, (self.clock, len));
        self.ages.insert(self.clock, leaf);
    }

    /// Removes the leaf unused for longest, unless it was used after `since`.
    pub fn evict(&mut self, since: u64) -> Option<u32> {
        let (&age, &leaf) = self.ages.first_key_value().filter(|a| *a.0 <= since)?;
        self.ages.remove(&age);
        self.held -= self.leaves.remove(&leaf).map_or(0, |l| l.1);
        Some(leaf)
    }
}
