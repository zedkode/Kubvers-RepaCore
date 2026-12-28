//! Grammar compression. Both algorithms produce a straight-line program: rule `i` defines symbol
//! `sigma + i` from smaller symbols only, so expansion always ends.

use repacore_core::bytes::{Reader, put_uv};
use repacore_core::{Error, Result, corrupt};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grammar {
    /// Terminals are 0..sigma.
    pub sigma: u32,
    pub rules: Vec<Vec<u32>>,
    pub start: Vec<u32>,
}

impl Grammar {
    pub fn symbols(&self) -> usize {
        self.start.len() + self.rules.iter().map(Vec::len).sum::<usize>()
    }

    pub fn expand(&self, limit: usize) -> Result<Vec<u32>> {
        let mut out = Vec::new();
        let mut stack: Vec<(&[u32], usize)> = vec![(&self.start, 0)];
        while let Some((body, at)) = stack.pop() {
            let Some(&s) = body.get(at) else { continue };
            stack.push((body, at + 1));
            if s < self.sigma {
                if out.len() == limit {
                    return Err(Error::Limit("grammar expands beyond the expected length".into()));
                }
                out.push(s);
            } else {
                stack.push((&self.rules[(s - self.sigma) as usize], 0));
            }
        }
        Ok(out)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut o = Vec::new();
        for v in [self.sigma as usize, self.rules.len(), self.start.len()] {
            put_uv(&mut o, v as u64);
        }
        self.rules.iter().for_each(|r| put_uv(&mut o, r.len() as u64));
        self.rules.iter().flatten().chain(&self.start).for_each(|&s| put_uv(&mut o, u64::from(s)));
        o
    }

    pub fn decode(d: &[u8]) -> Result<Self> {
        let mut r = Reader::new(d);
        let sigma = u32::try_from(r.uv()?).map_err(|_| Error::Limit("alphabet".into()))?;
        let (n, m) = (r.uv_usize()?, r.uv_usize()?);
        if n > r.remaining() || m > r.remaining() || u64::from(sigma) + n as u64 > u64::from(u32::MAX) {
            return Err(Error::Truncated("grammar".into()));
        }
        let lens = (0..n).map(|_| r.uv_usize()).collect::<Result<Vec<_>>>()?;
        let mut body = |len: usize, bound: u32| {
            if len == 0 || len > r.remaining() {
                return corrupt("rule length");
            }
            (0..len)
                .map(|_| match r.uv()? {
                    s if s < u64::from(bound) => Ok(s as u32),
                    _ => corrupt("rule refers to itself or to a later rule"),
                })
                .collect::<Result<Vec<_>>>()
        };
        let rules = lens.iter().enumerate().map(|(i, &l)| body(l, sigma + i as u32)).collect::<Result<Vec<_>>>()?;
        let start = if m == 0 { Vec::new() } else { body(m, sigma + n as u32)? };
        r.finish()?;
        Ok(Self { sigma, rules, start })
    }

    /// Replaces rules used once by their body, renumbers the rest and keeps the order.
    fn prune(mut self) -> Self {
        let n = self.rules.len();
        let mut uses = vec![0usize; n];
        for &s in self.rules.iter().flatten().chain(&self.start) {
            if s >= self.sigma {
                uses[(s - self.sigma) as usize] += 1;
            }
        }
        let mut names = vec![0u32; n];
        let mut kept: Vec<Vec<u32>> = Vec::new();
        let mut inlined: Vec<Vec<u32>> = vec![Vec::new(); n];
        let sigma = self.sigma;
        let rewrite = |body: &[u32], names: &[u32], inlined: &mut [Vec<u32>], uses: &[usize]| {
            let mut out = Vec::with_capacity(body.len());
            for &s in body {
                let i = s.wrapping_sub(sigma) as usize;
                if s < sigma {
                    out.push(s);
                } else if uses[i] == 1 {
                    out.append(&mut inlined[i]);
                } else {
                    out.push(names[i]);
                }
            }
            out
        };
        for i in 0..n {
            let body = rewrite(&self.rules[i], &names, &mut inlined, &uses);
            if uses[i] == 1 {
                inlined[i] = body;
            } else if uses[i] > 1 {
                names[i] = sigma + kept.len() as u32;
                kept.push(body);
            }
        }
        self.start = rewrite(&self.start, &names, &mut inlined, &uses);
        self.rules = kept;
        self
    }
}

/// Re-Pair: replaces the most frequent pairs by new symbols, many per pass, until no pair occurs
/// `least` times.
pub fn repair(input: &[u32], sigma: u32, least: u32) -> Grammar {
    let mut seq = input.to_vec();
    let mut rules: Vec<Vec<u32>> = Vec::new();
    loop {
        let mut count: HashMap<(u32, u32), u32> = HashMap::new();
        let mut i = 0;
        while i + 1 < seq.len() {
            *count.entry((seq[i], seq[i + 1])).or_default() += 1;
            // Overlapping pairs of a run can be replaced only half the time.
            i += if i + 2 < seq.len() && seq[i] == seq[i + 1] && seq[i + 1] == seq[i + 2] { 2 } else { 1 };
        }
        let mut top: Vec<((u32, u32), u32)> = count.into_iter().filter(|c| c.1 >= least.max(2)).collect();
        if top.is_empty() {
            break;
        }
        top.sort_unstable_by_key(|&(p, n)| (std::cmp::Reverse(n), p));
        // Pairs replaced in one pass must not be able to overlap, or repeats would lose alignment.
        let floor = top[0].1 / 2;
        let (mut firsts, mut seconds) = (HashSet::new(), HashSet::new());
        let base = rules.len();
        let mut chosen: HashMap<(u32, u32), u32> = HashMap::new();
        for &((a, b), _) in top.iter().take_while(|c| c.1 >= floor) {
            if !seconds.contains(&a) && !firsts.contains(&b) && (a != b || !firsts.contains(&a)) {
                firsts.insert(a);
                seconds.insert(b);
                chosen.insert((a, b), sigma + (base + chosen.len()) as u32);
            }
        }
        rules.resize(base + chosen.len(), Vec::new());
        for (&(a, b), &s) in &chosen {
            rules[(s - sigma) as usize] = vec![a, b];
        }
        let (mut r, mut w) = (0, 0);
        while r < seq.len() {
            let pair = seq.get(r + 1).and_then(|&b| chosen.get(&(seq[r], b)));
            seq[w] = pair.copied().unwrap_or(seq[r]);
            r += if pair.is_some() { 2 } else { 1 };
            w += 1;
        }
        seq.resize(w, 0);
    }
    Grammar { sigma, rules, start: seq }.prune()
}

/// Sequitur (Nevill-Manning and Witten): online, no digram occurs twice, every rule is used twice.
pub fn sequitur(input: &[u32], sigma: u32) -> Grammar {
    let mut s = Sequitur { nodes: Vec::new(), digrams: HashMap::new(), guards: Vec::new(), uses: Vec::new() };
    s.new_rule();
    for &t in input {
        let last = s.nodes[s.guards[0]].prev;
        s.insert_after(last, u64::from(t));
        let new = s.nodes[s.guards[0]].prev;
        s.check(s.nodes[new].prev);
    }
    s.finish(sigma)
}

const RULE: u64 = 1 << 32;
const GUARD: u64 = 1 << 33;

struct Node {
    v: u64,
    prev: usize,
    next: usize,
    dead: bool,
}

struct Sequitur {
    nodes: Vec<Node>,
    digrams: HashMap<(u64, u64), usize>,
    guards: Vec<usize>,
    uses: Vec<u32>,
}

impl Sequitur {
    fn new_rule(&mut self) -> u64 {
        let (id, n) = (self.guards.len() as u64, self.nodes.len());
        self.nodes.push(Node { v: GUARD | id, prev: n, next: n, dead: false });
        self.guards.push(n);
        self.uses.push(0);
        id
    }

    fn insert_after(&mut self, at: usize, v: u64) {
        let (n, next) = (self.nodes.len(), self.nodes[at].next);
        self.nodes.push(Node { v, prev: at, next, dead: false });
        self.nodes[at].next = n;
        self.nodes[next].prev = n;
        if v & RULE != 0 {
            self.uses[(v ^ RULE) as usize] += 1;
        }
    }

    fn forget(&mut self, a: usize) {
        let key = (self.nodes[a].v, self.nodes[self.nodes[a].next].v);
        if self.digrams.get(&key) == Some(&a) {
            self.digrams.remove(&key);
        }
    }

    fn unlink(&mut self, n: usize) {
        let (p, q, v) = (self.nodes[n].prev, self.nodes[n].next, self.nodes[n].v);
        self.forget(p);
        self.forget(n);
        self.nodes[p].next = q;
        self.nodes[q].prev = p;
        self.nodes[n].dead = true;
        if v & RULE != 0 {
            self.uses[(v ^ RULE) as usize] -= 1;
        }
    }

    /// Enforces digram uniqueness for the pair starting at `a`; true when something changed.
    fn check(&mut self, a: usize) -> bool {
        let b = self.nodes[a].next;
        if self.nodes[a].dead || (self.nodes[a].v | self.nodes[b].v) & GUARD != 0 {
            return false;
        }
        let key = (self.nodes[a].v, self.nodes[b].v);
        let Some(&m) = self.digrams.get(&key) else {
            self.digrams.insert(key, a);
            return false;
        };
        if m == a || self.nodes[m].next == a || b == m {
            return false;
        }
        let (before, after) = (self.nodes[m].prev, self.nodes[self.nodes[m].next].next);
        let rule = if before == after && self.nodes[before].v & GUARD != 0 {
            let r = self.nodes[before].v ^ GUARD;
            self.substitute(a, r);
            r
        } else {
            let r = self.new_rule();
            let g = self.guards[r as usize];
            self.insert_after(g, key.0);
            let first = self.nodes[g].next;
            self.insert_after(first, key.1);
            self.substitute(m, r);
            self.substitute(a, r);
            self.digrams.insert(key, first);
            r
        };
        // Rule utility: a rule left with one use is folded back into its only user.
        let first = self.nodes[self.guards[rule as usize]].next;
        for n in [first, self.nodes[first].next] {
            let v = self.nodes[n].v;
            if v & RULE != 0 && v & GUARD == 0 && !self.nodes[n].dead && self.uses[(v ^ RULE) as usize] == 1 {
                self.inline(n);
            }
        }
        true
    }

    fn substitute(&mut self, a: usize, rule: u64) {
        let (p, b) = (self.nodes[a].prev, self.nodes[a].next);
        self.unlink(a);
        self.unlink(b);
        self.insert_after(p, RULE | rule);
        let n = self.nodes[p].next;
        if !self.check(p) {
            self.check(n);
        }
    }

    fn inline(&mut self, n: usize) {
        let g = self.guards[(self.nodes[n].v ^ RULE) as usize];
        let (first, last) = (self.nodes[g].next, self.nodes[g].prev);
        let (p, q) = (self.nodes[n].prev, self.nodes[n].next);
        self.unlink(n);
        self.nodes[p].next = first;
        self.nodes[first].prev = p;
        self.nodes[last].next = q;
        self.nodes[q].prev = last;
        self.nodes[g].next = g;
        self.nodes[g].prev = g;
        let key = (self.nodes[last].v, self.nodes[q].v);
        if (key.0 | key.1) & GUARD == 0 {
            self.digrams.entry(key).or_insert(last);
        }
        let key = (self.nodes[p].v, self.nodes[first].v);
        if (key.0 | key.1) & GUARD == 0 {
            self.digrams.entry(key).or_insert(p);
        }
    }

    fn body(&self, rule: usize) -> Vec<u64> {
        let g = self.guards[rule];
        let (mut n, mut out) = (self.nodes[g].next, Vec::new());
        while n != g {
            out.push(self.nodes[n].v);
            n = self.nodes[n].next;
        }
        out
    }

    /// Orders rules so that each uses only earlier ones.
    fn finish(self, sigma: u32) -> Grammar {
        let mut name: HashMap<u64, u32> = HashMap::new();
        let mut rules = Vec::new();
        let mut stack = vec![(0usize, false)];
        let mut start = Vec::new();
        while let Some((r, ready)) = stack.pop() {
            if name.contains_key(&(r as u64)) {
                continue;
            }
            let body = self.body(r);
            if !ready {
                stack.push((r, true));
                stack.extend(body.iter().filter(|&&v| v & RULE != 0).map(|&v| ((v ^ RULE) as usize, false)));
                continue;
            }
            let b = body.iter().map(|&v| if v & RULE != 0 { name[&(v ^ RULE)] } else { v as u32 }).collect();
            if r == 0 {
                start = b;
            } else {
                name.insert(r as u64, sigma + rules.len() as u32);
                rules.push(b);
            }
        }
        Grammar { sigma, rules, start }.prune()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn toks(s: &[u8]) -> Vec<u32> {
        s.iter().map(|&b| u32::from(b)).collect()
    }

    #[test]
    fn repetitive_text_shrinks_and_expands_back() {
        let t = toks(&b"a rose is a rose is a rose. ".repeat(40));
        for g in [repair(&t, 256, 2), sequitur(&t, 256)] {
            assert_eq!(g.expand(t.len()).unwrap(), t);
            assert!(g.symbols() < t.len() / 10, "{} symbols", g.symbols());
            assert_eq!(Grammar::decode(&g.encode()).unwrap(), g);
            assert!(g.expand(t.len() - 1).is_err());
        }
    }

    #[test]
    fn cyclic_rules_are_rejected() {
        let g = Grammar { sigma: 2, rules: vec![vec![0, 2]], start: vec![2] };
        assert!(Grammar::decode(&g.encode()).is_err());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(400))]
        #[test]
        fn both_algorithms_are_exact(v in prop::collection::vec(0u32..4, 0..500)) {
            for g in [repair(&v, 4, 2), sequitur(&v, 4)] {
                prop_assert_eq!(g.expand(v.len()).unwrap(), v.clone());
                prop_assert_eq!(Grammar::decode(&g.encode()).unwrap(), g);
            }
        }

        #[test]
        fn garbage_never_panics(v in prop::collection::vec(any::<u8>(), 0..200)) {
            if let Ok(g) = Grammar::decode(&v) {
                let _ = g.expand(10_000);
            }
        }
    }
}
