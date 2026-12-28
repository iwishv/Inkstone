use super::latex::Picture;
use crate::editor::cache::FORMULAS;
use std::collections::{HashMap, HashSet};
type Key = (String, bool);
struct Entry {
    pic: Option<Picture>,
    cost: usize,
    last: u64,
}
#[derive(Default)]
pub(crate) struct Cache {
    entries: HashMap<Key, Entry>,
    pub(super) epoch: u64,
    clock: u64,
    pub(crate) hits: u64,
    pub(crate) bytes: usize,
    pub(crate) jobs: u64,
}
impl Cache {
    pub(crate) fn clear(&mut self) {
        *self = Self {
            epoch: self.epoch.wrapping_add(1),
            ..Default::default()
        };
    }
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
    #[cfg(feature = "layout-test")]
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub(crate) fn get(&self, key: &Key) -> Option<&Option<Picture>> {
        self.entries.get(key).map(|e| &e.pic)
    }
    pub(super) fn lookup(&mut self, key: &Key) -> Option<&Option<Picture>> {
        let e = self.entries.get_mut(key)?;
        self.clock += 1;
        e.last = self.clock;
        if e.pic.is_some() {
            self.hits += 1;
        }
        Some(&e.pic)
    }
    pub(super) fn insert(
        &mut self,
        key: Key,
        pic: Option<Picture>,
        visible: &HashSet<&Key>,
    ) -> bool {
        // Reserve both variants even before the first dark-mode draw.
        let cost = pic.as_ref().map_or(0, |p| p.bytes() * 2);
        if cost > FORMULAS {
            return false;
        }
        while self.entries.len() >= 512 || self.bytes + cost > FORMULAS {
            let victim = self
                .entries
                .iter()
                .filter(|(k, _)| !visible.contains(*k))
                .min_by_key(|(_, v)| v.last)
                .map(|(k, _)| k.clone());
            let Some(victim) = victim else { return false };
            self.bytes -= self.entries.remove(&victim).unwrap().cost;
        }
        self.clock += 1;
        self.bytes += cost;
        if let Some(old) = self.entries.insert(
            key,
            Entry {
                pic,
                cost,
                last: self.clock,
            },
        ) {
            self.bytes -= old.cost;
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn performance_formula_retains_recent_and_visible_entries() {
        let mut cache = Cache::default();
        let key = |i: usize| (format!("x_{i}"), true);
        for i in 0..512 {
            cache.insert(key(i), None, &HashSet::new());
        }
        assert!(cache.lookup(&key(0)).is_some());
        cache.insert(key(512), None, &HashSet::from([&key(1)]));
        assert!(cache.get(&key(0)).is_some());
        assert!(cache.get(&key(1)).is_some());
        assert!(cache.get(&key(2)).is_none());
        assert_eq!(cache.len(), 512);
        let epoch = cache.epoch;
        cache.clear();
        assert_ne!(epoch, cache.epoch);
        assert_eq!(cache.len(), 0);
    }
}
