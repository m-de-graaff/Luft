//! The transposition table: a fixed-size cache of search results keyed by
//! position hash, so a position reached by several move orders is searched once.

use crate::types::Move;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bound {
    /// The score is exact.
    Exact,
    /// The true score is at least this (the search failed high).
    Lower,
    /// The true score is at most this (the search failed low).
    Upper,
}

/// One stored result. 16 bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TtEntry {
    /// Full position hash; 0 marks an empty slot.
    pub key: u64,
    pub mv: Move,
    pub score: i16,
    pub depth: u8,
    pub bound: Bound,
    /// The search generation that wrote this entry.
    pub age: u8,
}

const EMPTY: TtEntry = TtEntry { key: 0, mv: Move::NULL, score: 0, depth: 0, bound: Bound::Upper, age: 0 };

pub struct Tt {
    entries: Vec<TtEntry>,
    age: u8,
}

impl Tt {
    /// A table using about `mb` megabytes (at least one entry).
    pub fn new(mb: usize) -> Tt {
        let len = (mb * 1024 * 1024 / std::mem::size_of::<TtEntry>()).max(1);
        Tt { entries: vec![EMPTY; len], age: 0 }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Empties every slot.
    pub fn clear(&mut self) {
        self.entries.fill(EMPTY);
        self.age = 0;
    }

    /// Marks the start of a new search, so entries from earlier ones are replaced first.
    pub fn new_search(&mut self) {
        self.age = self.age.wrapping_add(1);
    }

    fn index(&self, hash: u64) -> usize {
        // Maps the hash onto 0..len without needing a power-of-two size.
        ((hash as u128 * self.entries.len() as u128) >> 64) as usize
    }

    pub fn probe(&self, hash: u64) -> Option<TtEntry> {
        let entry = self.entries[self.index(hash)];
        (entry.key == hash && hash != 0).then_some(entry)
    }

    /// Stores a result. Keeps the old entry only when it is from this search,
    /// about a different position, deeper, and not exact.
    pub fn store(&mut self, hash: u64, mv: Move, score: i32, depth: i32, bound: Bound) {
        let idx = self.index(hash);
        let old = self.entries[idx];
        let depth = depth.clamp(0, u8::MAX as i32) as u8;
        if old.key != hash && old.age == self.age && old.depth > depth && bound != Bound::Exact {
            return;
        }
        // Keep a known best move when re-storing the same position without one.
        let mv = if mv == Move::NULL && old.key == hash { old.mv } else { mv };
        let score = score.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        self.entries[idx] = TtEntry { key: hash, mv, score, depth, bound, age: self.age };
    }
}
