// SPDX-License-Identifier: MIT
//! Small LRU map with the semantics of the C++ `cache::lru_cache` as used by the chatter code:
//! `put` makes an entry the most recent, `get` touches, `exists` does not, iteration goes most
//! recent first, and the least recent entry is evicted when the limit is exceeded.

use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone)]
pub(crate) struct Lru<V> {
    limit: usize,
    tick: u64,
    /// key -> (value, tick of last use)
    items: HashMap<String, (V, u64)>,
    /// tick -> key, oldest first
    order: BTreeMap<u64, String>,
}

impl<V> Lru<V> {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            limit,
            tick: 0,
            items: HashMap::new(),
            order: BTreeMap::new(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    pub(crate) fn put(&mut self, key: String, value: V) {
        self.tick += 1;
        if let Some((_, old)) = self.items.remove(&key) {
            self.order.remove(&old);
        }
        self.order.insert(self.tick, key.clone());
        self.items.insert(key, (value, self.tick));
        while self.items.len() > self.limit {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            self.items.remove(&oldest);
        }
    }

    pub(crate) fn exists(&self, key: &str) -> bool {
        self.items.contains_key(key)
    }

    /// Reads and makes the entry the most recent.
    pub(crate) fn get(&mut self, key: &str) -> Option<&V> {
        let (_, old) = self.items.get(key)?;
        let old = *old;
        self.order.remove(&old);
        self.tick += 1;
        self.order.insert(self.tick, key.to_owned());
        let entry = self.items.get_mut(key)?;
        entry.1 = self.tick;
        Some(&entry.0)
    }

    /// Most recent first.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&String, &V)> {
        self.order.values().rev().filter_map(|key| {
            self.items
                .get_key_value(key)
                .map(|(key, (value, _))| (key, value))
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::Lru;

    fn keys(lru: &Lru<i32>) -> Vec<&str> {
        lru.iter().map(|(k, _)| k.as_str()).collect()
    }

    #[test]
    fn put_makes_entries_most_recent_first() {
        let mut lru = Lru::new(3);
        lru.put("a".into(), 1);
        lru.put("b".into(), 2);
        lru.put("c".into(), 3);
        assert_eq!(keys(&lru), ["c", "b", "a"]);
        assert_eq!(lru.len(), 3);
    }

    #[test]
    fn exceeding_the_limit_evicts_the_least_recent() {
        let mut lru = Lru::new(2);
        lru.put("a".into(), 1);
        lru.put("b".into(), 2);
        lru.put("c".into(), 3);
        assert_eq!(keys(&lru), ["c", "b"]);
        assert!(!lru.exists("a"));
        assert_eq!(lru.len(), 2);
    }

    #[test]
    fn get_touches_but_exists_does_not() {
        let mut lru = Lru::new(2);
        lru.put("a".into(), 1);
        lru.put("b".into(), 2);

        assert!(lru.exists("a"));
        assert_eq!(keys(&lru), ["b", "a"], "exists must not reorder");

        assert_eq!(lru.get("a"), Some(&1));
        assert_eq!(keys(&lru), ["a", "b"]);

        lru.put("c".into(), 3);
        assert!(lru.exists("a"), "the touched entry survives");
        assert!(!lru.exists("b"));
    }

    #[test]
    fn put_on_an_existing_key_replaces_and_refreshes() {
        let mut lru = Lru::new(2);
        lru.put("a".into(), 1);
        lru.put("b".into(), 2);
        lru.put("a".into(), 10);
        assert_eq!(lru.len(), 2);
        assert_eq!(keys(&lru), ["a", "b"]);
        assert_eq!(lru.get("a"), Some(&10));
    }

    #[test]
    fn get_of_a_missing_key_is_none_and_changes_nothing() {
        let mut lru = Lru::new(2);
        lru.put("a".into(), 1);
        assert_eq!(lru.get("zzz"), None);
        assert_eq!(keys(&lru), ["a"]);
    }

    #[test]
    fn a_zero_limit_keeps_nothing() {
        let mut lru = Lru::new(0);
        lru.put("a".into(), 1);
        assert_eq!(lru.len(), 0);
        assert!(!lru.exists("a"));
    }
}
