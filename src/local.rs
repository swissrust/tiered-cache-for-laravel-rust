use std::collections::HashMap;
#[cfg(feature = "redis")]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;

/// How the process's memory has served the cache since the process started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Stats {
    /// Reads answered from the process's memory, without asking the shared store.
    pub local_hits: u64,
    /// Reads the shared store answered with a value.
    pub shared_hits: u64,
    /// Reads no store had a value for.
    pub misses: u64,
    /// Copies dropped because another instance changed their key.
    pub invalidations: u64,
    /// How many values the process holds in memory right now.
    pub entries: usize,
}

/// The values one process keeps in memory, for every tiered store.
///
/// The newest values are in `young`. When `young` is half the capacity, it becomes `old` and what
/// was `old` is dropped, so a value that isn't read for two rounds goes, and nothing is ever
/// searched for the oldest value.
pub(crate) struct Local {
    /// Tells this process's messages from the others'.
    #[cfg(feature = "redis")]
    pub(crate) origin: String,
    #[cfg(feature = "redis")]
    pub(crate) listening: AtomicBool,
    half: usize,
    values: Mutex<Generations>,
    local_hits: AtomicU64,
    shared_hits: AtomicU64,
    misses: AtomicU64,
    invalidations: AtomicU64,
}

#[derive(Default)]
struct Generations {
    young: HashMap<String, Kept>,
    old: HashMap<String, Kept>,
}

#[derive(Clone)]
struct Kept {
    value: String,
    until: Instant,
}

impl Local {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            #[cfg(feature = "redis")]
            origin: origin(),
            #[cfg(feature = "redis")]
            listening: AtomicBool::new(false),
            half: (capacity / 2).max(1),
            values: Mutex::default(),
            local_hits: AtomicU64::new(0),
            shared_hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            invalidations: AtomicU64::new(0),
        }
    }

    pub(crate) fn stats(&self) -> Stats {
        let values = self.values();

        Stats {
            local_hits: self.local_hits.load(Ordering::Relaxed),
            shared_hits: self.shared_hits.load(Ordering::Relaxed),
            misses: self.misses.load(Ordering::Relaxed),
            invalidations: self.invalidations.load(Ordering::Relaxed),
            entries: values.young.len()
                + values
                    .old
                    .keys()
                    .filter(|key| !values.young.contains_key(*key))
                    .count(),
        }
    }

    pub(crate) fn get(&self, store: &str, key: &str) -> Option<String> {
        let id = id_of(store, key);
        let mut values = self.values();
        let now = Instant::now();

        if let Some(kept) = values.young.get(&id) {
            if kept.until > now {
                self.local_hits.fetch_add(1, Ordering::Relaxed);
                return Some(kept.value.clone());
            }
            values.young.remove(&id);
            return None;
        }

        let kept = values.old.remove(&id).filter(|kept| kept.until > now)?;
        let value = kept.value.clone();
        values.keep(id, kept, self.half);
        self.local_hits.fetch_add(1, Ordering::Relaxed);

        Some(value)
    }

    pub(crate) fn put(&self, store: &str, key: &str, value: String, lifetime: Duration) {
        if lifetime.is_zero() {
            return;
        }

        let kept = Kept {
            value,
            until: Instant::now() + lifetime,
        };
        self.values().keep(id_of(store, key), kept, self.half);
    }

    pub(crate) fn forget(&self, store: &str, key: &str) -> bool {
        let id = id_of(store, key);
        let mut values = self.values();

        values.young.remove(&id).is_some() | values.old.remove(&id).is_some()
    }

    pub(crate) fn flush(&self, store: &str) {
        let prefix = id_of(store, "");
        let mut values = self.values();

        values.young.retain(|id, _| !id.starts_with(&prefix));
        values.old.retain(|id, _| !id.starts_with(&prefix));
    }

    #[cfg(feature = "redis")]
    pub(crate) fn flush_everything(&self) {
        *self.values() = Generations::default();
    }

    pub(crate) fn count_shared(&self, hit: bool) {
        let counter = if hit { &self.shared_hits } else { &self.misses };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(feature = "redis")]
    pub(crate) fn count_invalidation(&self) {
        self.invalidations.fetch_add(1, Ordering::Relaxed);
    }

    fn values(&self) -> MutexGuard<'_, Generations> {
        self.values.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Generations {
    fn keep(&mut self, id: String, kept: Kept, half: usize) {
        if self.young.len() >= half && !self.young.contains_key(&id) {
            self.old = std::mem::take(&mut self.young);
        }
        self.young.insert(id, kept);
    }
}

#[cfg(feature = "redis")]
fn origin() -> String {
    static PROCESSES: AtomicU64 = AtomicU64::new(0);

    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());

    // Counted too, because tests run several applications in one process.
    format!(
        "{}-{}-{started:x}",
        std::process::id(),
        PROCESSES.fetch_add(1, Ordering::Relaxed)
    )
}

fn id_of(store: &str, key: &str) -> String {
    format!("{store}\u{0}{key}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn values_that_are_not_read_make_room_for_new_ones() {
        let local = Local::new(4);

        local.put("tiered", "a", "1".into(), MINUTE);
        local.put("tiered", "b", "2".into(), MINUTE);
        local.put("tiered", "c", "3".into(), MINUTE);
        assert_eq!(
            local.get("tiered", "a").as_deref(),
            Some("1"),
            "a read keeps a value"
        );
        local.put("tiered", "d", "4".into(), MINUTE);
        local.put("tiered", "e", "5".into(), MINUTE);

        assert_eq!(local.get("tiered", "b"), None);
        assert_eq!(local.get("tiered", "a").as_deref(), Some("1"));
        assert_eq!(local.get("tiered", "e").as_deref(), Some("5"));
        assert!(local.stats().entries <= 4);
    }

    #[test]
    fn a_value_is_gone_after_its_lifetime() {
        let local = Local::new(10);

        local.put("tiered", "a", "1".into(), Duration::from_millis(20));
        std::thread::sleep(Duration::from_millis(40));

        assert_eq!(local.get("tiered", "a"), None);
    }

    #[test]
    fn flushing_one_store_leaves_the_others() {
        let local = Local::new(10);

        local.put("tiered", "a", "1".into(), MINUTE);
        local.put("reports", "a", "2".into(), MINUTE);
        local.flush("tiered");

        assert_eq!(local.get("tiered", "a"), None);
        assert_eq!(local.get("reports", "a").as_deref(), Some("2"));
    }
}
