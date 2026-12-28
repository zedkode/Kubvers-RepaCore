//! Leaves hold data; everything above them is described here. An atom is a stretch of a leaf
//! (Reference) or such a stretch repeated (Repeat); a rule is a list of atoms and earlier rules
//! (Sequence). Because a rule can only name earlier rules, the graph has no cycles.

use repacore_core::bytes::{Reader, put_blob, put_uv, unzigzag, zigzag};
use repacore_core::{Error, Limits, Result, corrupt};
use repacore_grammar::{Grammar, repair, sequitur};
use std::collections::HashMap;

/// `len` bytes from offset `at` of leaf `leaf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Piece {
    pub leaf: u32,
    pub at: u64,
    pub len: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Atom {
    pub piece: Piece,
    pub count: u64,
}

#[derive(Debug, Clone)]
pub struct Graph {
    pub atoms: Vec<Atom>,
    pub grammar: Grammar,
}

impl Graph {
    /// Builds the smallest description found for a list of consecutive pieces.
    pub fn build(pieces: &[Piece], hierarchy: bool) -> Self {
        let mut atoms: Vec<Atom> = Vec::new();
        let mut names: HashMap<Atom, u32> = HashMap::new();
        let mut seq = Vec::new();
        let mut i = 0;
        while i < pieces.len() {
            let piece = pieces[i];
            let count = if hierarchy { pieces[i..].iter().take_while(|&&p| p == piece).count() } else { 1 };
            let atom = Atom { piece, count: count as u64 };
            seq.push(*names.entry(atom).or_insert_with(|| {
                atoms.push(atom);
                atoms.len() as u32 - 1
            }));
            i += count;
        }
        let sigma = atoms.len() as u32;
        let flat = Grammar { sigma, rules: Vec::new(), start: seq };
        // Without repeated atoms no rule can pay off.
        let grammar = if hierarchy && atoms.len() < flat.start.len() {
            let all =
                [repair(&flat.start, sigma, 2), repair(&flat.start, sigma, 3), sequitur(&flat.start, sigma), flat];
            all.into_iter().min_by_key(|g| g.encode().len()).unwrap_or_else(|| unreachable!())
        } else {
            flat
        };
        Self { atoms, grammar }
    }

    /// Columns rather than records: the general-purpose coder that follows prefers them.
    pub fn encode(&self) -> Vec<u8> {
        let mut o = Vec::new();
        put_uv(&mut o, self.atoms.len() as u64);
        let mut last = Piece { leaf: 0, at: 0, len: 0 };
        for a in &self.atoms {
            put_uv(&mut o, zigzag(i64::from(a.piece.leaf) - i64::from(last.leaf)));
            last = a.piece;
        }
        last = Piece { leaf: u32::MAX, at: 0, len: 0 };
        for a in &self.atoms {
            // Most pieces continue where the previous one of the same leaf ended.
            let guess = if a.piece.leaf == last.leaf { last.at + last.len } else { 0 };
            put_uv(&mut o, zigzag(a.piece.at as i64 - guess as i64));
            last = a.piece;
        }
        self.atoms.iter().for_each(|a| put_uv(&mut o, a.piece.len));
        self.atoms.iter().for_each(|a| put_uv(&mut o, a.count - 1));
        put_blob(&mut o, &self.grammar.encode());
        o
    }

    /// `lens` are the lengths of the leaves, against which every piece is checked.
    pub fn decode(d: &[u8], lens: &[u64], lim: &Limits) -> Result<Self> {
        let mut r = Reader::new(d);
        let n = r.uv_usize()?;
        if n > r.remaining() {
            return Err(Error::Truncated("graph".into()));
        }
        lim.alloc((n * size_of::<Atom>()) as u64, "graph")?;
        let mut atoms = vec![Atom { piece: Piece { leaf: 0, at: 0, len: 0 }, count: 0 }; n];
        let mut leaf = 0i64;
        for a in &mut atoms {
            leaf = leaf.wrapping_add(unzigzag(r.uv()?));
            a.piece.leaf = match u32::try_from(leaf) {
                Ok(l) if (l as usize) < lens.len() => l,
                _ => return corrupt("graph names a missing leaf"),
            };
        }
        let mut offsets = Vec::with_capacity(n);
        for _ in 0..n {
            offsets.push(unzigzag(r.uv()?));
        }
        for a in &mut atoms {
            a.piece.len = r.uv()?;
        }
        for a in &mut atoms {
            a.count = r.uv()?.checked_add(1).map_or_else(|| corrupt("repeat count"), Ok)?;
        }
        let mut last = Piece { leaf: u32::MAX, at: 0, len: 0 };
        for (a, offset) in atoms.iter_mut().zip(offsets) {
            let guess = if a.piece.leaf == last.leaf { last.at + last.len } else { 0 };
            a.piece.at = guess.wrapping_add_signed(offset);
            let end = a.piece.at.checked_add(a.piece.len);
            if a.piece.len == 0 || end.is_none_or(|e| e > lens[a.piece.leaf as usize]) {
                return corrupt("graph points outside a leaf");
            }
            last = a.piece;
        }
        let grammar = Grammar::decode(r.blob()?)?;
        r.finish()?;
        // Rules of one symbol would let a small archive cause unbounded work without output.
        if grammar.sigma as usize != atoms.len() || grammar.rules.iter().any(|r| r.len() < 2) {
            return corrupt("graph rules");
        }
        Ok(Self { atoms, grammar })
    }

    /// Iterates over the pieces of the file in order, without recursion.
    pub fn expand(&self) -> Expand<'_> {
        Expand { g: self, stack: vec![(&self.grammar.start, 0)], again: None }
    }
}

pub struct Expand<'a> {
    g: &'a Graph,
    stack: Vec<(&'a [u32], usize)>,
    again: Option<Atom>,
}

impl Iterator for Expand<'_> {
    type Item = Piece;

    fn next(&mut self) -> Option<Piece> {
        if let Some(a) = &mut self.again {
            let p = a.piece;
            a.count -= 1;
            if a.count == 0 {
                self.again = None;
            }
            return Some(p);
        }
        loop {
            let (body, at) = self.stack.last_mut()?;
            let Some(&s) = body.get(*at) else {
                self.stack.pop();
                continue;
            };
            *at += 1;
            // A finished list leaves the stack before its last symbol opens another one.
            if *at == body.len() {
                self.stack.pop();
            }
            match self.g.atoms.get(s as usize) {
                Some(&a) => {
                    if a.count > 1 {
                        self.again = Some(Atom { count: a.count - 1, ..a });
                    }
                    return Some(a.piece);
                }
                None => self.stack.push((&self.g.grammar.rules[s as usize - self.g.atoms.len()], 0)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn repeats_of_repeats_stay_small() {
        let p = |leaf, len| Piece { leaf, at: 0, len };
        let page: Vec<Piece> = [vec![p(0, 5); 40], vec![p(1, 7), p(2, 9)]].concat();
        let all = page.repeat(1000);
        let g = Graph::build(&all, true);
        assert!(g.encode().len() < 80, "{}", g.encode().len());
        assert!(g.expand().eq(all.iter().copied()));
        let back = Graph::decode(&g.encode(), &[5, 7, 9], &Limits::default()).unwrap();
        assert!(back.expand().eq(all));
        assert!(
            Graph::decode(&g.encode(), &[5, 7, 8], &Limits::default()).is_err()
                && Graph::decode(&g.encode(), &[5, 7], &Limits::default()).is_err()
        );
    }

    proptest! {
        #[test]
        fn any_list_of_pieces_comes_back(v in prop::collection::vec((0u32..4, 0u64..3, 1u64..4), 0..300), hierarchy: bool) {
            let pieces: Vec<Piece> = v.into_iter().map(|(leaf, at, len)| Piece { leaf, at, len }).collect();
            let g = Graph::build(&pieces, hierarchy);
            let back = Graph::decode(&g.encode(), &[9; 4], &Limits::default()).unwrap();
            prop_assert!(back.expand().eq(pieces));
        }

        #[test]
        fn garbage_never_panics(v in prop::collection::vec(any::<u8>(), 0..300)) {
            if let Ok(g) = Graph::decode(&v, &[3, 1000], &Limits::default()) {
                g.expand().take(10_000).for_each(drop);
            }
        }
    }
}
