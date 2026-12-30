//! In-memory TTL cache shared by API adapters for the lifetime of the server
//! process. The same address / same month is never fetched twice within the TTL.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Entry {
    value: String,
    inserted: Instant,
}

struct Inner {
    entries: HashMap<String, Entry>,
    order: Vec<String>,
}

pub struct TtlCache {
    ttl: Duration,
    max_entries: usize,
    inner: Mutex<Inner>,
}

impl TtlCache {
    pub fn new(ttl: Duration, max_entries: usize) -> Self {
        TtlCache {
            ttl,
            max_entries: max_entries.max(1),
            inner: Mutex::new(Inner {
                entries: HashMap::new(),
                order: Vec::new(),
            }),
        }
    }

    /// Look up a value if it has not expired. Expired entries are dropped.
    pub fn get(&self, key: &str) -> Option<String> {
        let now = Instant::now();
        let mut inner = self.lock();
        let fresh = match inner.entries.get(key) {
            Some(e) if now.duration_since(e.inserted) < self.ttl => Some(e.value.clone()),
            _ => None,
        };
        if fresh.is_none() && inner.entries.contains_key(key) {
            inner.entries.remove(key);
            inner.order.retain(|k| k != key);
        }
        fresh
    }

    /// Insert or replace a value, evicting the oldest entries beyond the cap.
    pub fn insert(&self, key: &str, value: String) {
        let now = Instant::now();
        let mut inner = self.lock();
        if !inner.entries.contains_key(key) {
            inner.order.push(key.to_string());
        }
        inner.entries.insert(
            key.to_string(),
            Entry {
                value,
                inserted: now,
            },
        );
        while inner.entries.len() > self.max_entries {
            let oldest = inner.order.remove(0);
            inner.entries.remove(&oldest);
        }
    }

    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        let mut inner = self.lock();
        inner.entries.clear();
        inner.order.clear();
    }

    pub fn ttl(&self) -> Duration {
        self.ttl
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        match self.inner.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_and_expires() {
        let cache = TtlCache::new(Duration::from_millis(30), 8);
        cache.insert("k", "v".to_string());
        assert_eq!(cache.get("k").as_deref(), Some("v"));
        std::thread::sleep(Duration::from_millis(45));
        assert_eq!(cache.get("k"), None);
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn evicts_oldest_beyond_capacity() {
        let cache = TtlCache::new(Duration::from_secs(60), 2);
        cache.insert("a", "1".to_string());
        cache.insert("b", "2".to_string());
        cache.insert("c", "3".to_string());
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.get("a"), None);
        assert_eq!(cache.get("b").as_deref(), Some("2"));
        assert_eq!(cache.get("c").as_deref(), Some("3"));
        // Replacing an existing key does not grow the cache.
        cache.insert("b", "22".to_string());
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.get("b").as_deref(), Some("22"));
    }

    #[test]
    fn clear_empties() {
        let cache = TtlCache::new(Duration::from_secs(60), 4);
        cache.insert("a", "1".to_string());
        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.ttl(), Duration::from_secs(60));
    }
}
