//! Connects C callbacks to Rust closures without handing out raw pointers.
//!
//! Some system interfaces take a context pointer and do not say whether a
//! callback can still be running when unregistering returns. Here the context is
//! only a number. A late callback looks it up, finds nothing and returns.

use std::sync::{Arc, Mutex, PoisonError};

pub(crate) struct Registry<T: ?Sized> {
    entries: Mutex<Entries<T>>,
}

struct Entries<T: ?Sized> {
    last_id: usize,
    items: Vec<(usize, Arc<T>)>,
}

impl<T: ?Sized> Registry<T> {
    pub(crate) const fn new() -> Self {
        Self { entries: Mutex::new(Entries { last_id: 0, items: Vec::new() }) }
    }

    /// Ids start at 1 and are not reused, so none of them looks like a null pointer.
    pub(crate) fn insert(&self, value: Arc<T>) -> usize {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.last_id += 1;
        let id = entries.last_id;
        entries.items.push((id, value));
        id
    }

    pub(crate) fn get(&self, id: usize) -> Option<Arc<T>> {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.items.iter().find(|(key, _)| *key == id).map(|(_, value)| Arc::clone(value))
    }

    /// Returns the value so that it is dropped after the lock is released.
    pub(crate) fn remove(&self, id: usize) -> Option<Arc<T>> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let index = entries.items.iter().position(|(key, _)| *key == id)?;
        Some(entries.items.swap_remove(index).1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_values_until_they_are_removed() {
        let registry = Registry::new();
        let first = registry.insert(Arc::new("first"));
        let second = registry.insert(Arc::new("second"));
        assert_ne!(first, 0);
        assert_eq!(registry.get(first).as_deref(), Some(&"first"));

        assert_eq!(registry.remove(first).as_deref(), Some(&"first"));
        assert_eq!(registry.get(first), None);
        assert_eq!(registry.remove(first), None);
        assert_eq!(registry.get(second).as_deref(), Some(&"second"));
    }

    #[test]
    fn never_reuses_an_id() {
        let registry = Registry::new();
        let old = registry.insert(Arc::new(1));
        registry.remove(old);
        assert_ne!(registry.insert(Arc::new(2)), old);
    }
}
