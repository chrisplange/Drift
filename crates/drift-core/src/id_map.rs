//! Maps and sets keyed by the ids a document hands out, for passes that look up every entity
//! of a big drawing each frame.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;

use crate::EntityId;

/// A hasher for ids (#253): the scene index's maps and the journal are looked up hundreds of
/// thousands of times a frame in a drag of a big drawing, and SipHash's guard against chosen
/// keys is no use for ids the document hands out.
///
/// The ids of a block of 16 go side by side in the table, and blocks where Fx's multiply (as
/// rustc's own maps use) puts them. Most passes go through a drawing in id order, and with
/// each id somewhere else the wait for memory was most of a look-up. (Blocks only: ids all in
/// a row would pile up where two runs of them fall on the same part of the table.)
#[derive(Clone, Copy, Default)]
pub struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(n as u64);
    }

    fn write_u64(&mut self, n: u64) {
        let block = (self.0.rotate_left(5) ^ (n >> 4)).wrapping_mul(SPREAD);
        // (Each of a block in the tag too, the top seven bits, of 64 or on wasm of 32: a
        // look-up of an id that isn't there would otherwise stop at each of the 16.)
        let one = n & 15;
        self.0 = ((block << 4) | one) ^ (one << 57) ^ (one << 25);
    }

    // (What an enum's variant is hashed by, before the id it holds: spread over all the bits,
    // so ids of different kinds, which all count from 1, don't fall together.)
    fn write_isize(&mut self, n: isize) {
        self.0 = (self.0.rotate_left(5) ^ (n as u64)).wrapping_mul(SPREAD);
    }
}

/// Fx's multiplier.
const SPREAD: u64 = 0x51_7c_c1_b7_27_22_0a_95;

/// What to hash ids with, for maps of something else than an [`EntityId`].
pub type IdBuild = BuildHasherDefault<IdHasher>;
/// Something of each entity, looked up often (see [`IdHasher`]).
pub type IdMap<V> = HashMap<EntityId, V, IdBuild>;
/// Entity ids looked up often: once per entity of the drawing, say (see [`IdHasher`]).
pub type IdSet = HashSet<EntityId, IdBuild>;

#[cfg(test)]
mod tests {
    use std::hash::BuildHasher;

    use super::*;

    /// Every id of a drawing has a place of its own in a table with room for them (the low
    /// bits of its hash), next to its neighbors', and the tags a table tells the ids that
    /// share a place apart by (the top seven bits) are spread evenly.
    #[test]
    fn neighboring_ids_go_side_by_side_and_none_in_anothers_place() {
        let hash = |n: u32| IdBuild::default().hash_one(EntityId(n));
        let mask = (1 << 17) - 1;
        let places: HashSet<u64> = (0..1 << 17).map(|n| hash(n) & mask).collect();
        assert_eq!(places.len(), 1 << 17);
        for n in (0..100_000).filter(|n| n % 16 != 15) {
            assert_eq!((hash(n) & mask) + 1, hash(n + 1) & mask, "{n}");
        }
        let mut tags = [0; 128];
        for n in 0..1 << 17 {
            tags[(hash(n) >> 57) as usize] += 1;
        }
        let even = (1 << 17) / 128;
        assert!(
            tags.iter().all(|t| (even / 2..even * 2).contains(t)),
            "{tags:?}"
        );
        // Sixteen neighbors have sixteen tags.
        for top in [57, 25] {
            let block: HashSet<u64> = (32..48).map(|n| (hash(n) >> top) & 127).collect();
            assert_eq!(block.len(), 16);
        }
    }

    /// The same numbers as ids of different kinds, as the journal has them, hash apart.
    #[test]
    fn ids_of_different_kinds_hash_apart() {
        #[derive(Hash)]
        enum Key {
            Entity(u32),
            Constraint(u32),
            Placement(u32),
            Driven(u32),
        }
        let hash = |k: Key| IdBuild::default().hash_one(k);
        let all: HashSet<u64> = (0..20_000)
            .flat_map(|n| {
                [
                    Key::Entity(n),
                    Key::Constraint(n),
                    Key::Placement(n),
                    Key::Driven(n),
                ]
            })
            .map(hash)
            .collect();
        assert_eq!(all.len(), 80_000);
    }
}
