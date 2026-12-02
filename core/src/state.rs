//! Reactive state primitives, action dispatching, and change versioning.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// A light observable value container. Tracks modifications via an atomic version counter.
#[derive(Debug)]
pub struct Signal<T> {
    value: Mutex<T>,
    version: AtomicU64,
}

impl<T> Signal<T> {
    pub fn new(initial: T) -> Self {
        Self {
            value: Mutex::new(initial),
            version: AtomicU64::new(1),
        }
    }

    pub fn get_cloned(&self) -> T
    where
        T: Clone,
    {
        self.value.lock().unwrap().clone()
    }

    /// Read a value without cloning it. The callback runs under the value lock;
    /// it must not re-enter this signal or perform blocking work.
    pub fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let guard = self.value.lock().unwrap();
        f(&guard)
    }

    /// Obtain a coherent version/value snapshot only when the version differs.
    /// Pass 0 for the initial read. The lock pairs the version with the value.
    pub fn get_cloned_if_changed(&self, last_version: u64) -> Option<(u64, T)>
    where
        T: Clone,
    {
        let guard = self.value.lock().unwrap();
        let version = self.version.load(Ordering::Relaxed);
        (version != last_version).then(|| (version, guard.clone()))
    }

    pub fn set(&self, new_val: T) {
        let mut guard = self.value.lock().unwrap();
        *guard = new_val;
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let mut guard = self.value.lock().unwrap();
        let r = f(&mut *guard);
        self.version.fetch_add(1, Ordering::Relaxed);
        r
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Relaxed)
    }
}

/// A decoupled FIFO command/action dispatcher.
#[derive(Debug, Clone)]
pub struct ActionBus<A> {
    queue: Arc<Mutex<Vec<A>>>,
}

impl<A> Default for ActionBus<A> {
    fn default() -> Self {
        Self {
            queue: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl<A> ActionBus<A> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn send(&self, action: A) {
        self.queue.lock().unwrap().push(action);
    }

    pub fn drain(&self) -> Vec<A> {
        let mut guard = self.queue.lock().unwrap();
        std::mem::take(&mut *guard)
    }

    /// Append pending actions to a caller-owned reusable buffer in FIFO order.
    /// The queue retains its capacity. Clear the output after processing to
    /// reuse its allocation as well. Existing output entries are preserved.
    pub fn drain_into(&self, output: &mut Vec<A>) {
        output.append(&mut self.queue.lock().unwrap());
    }

    pub fn is_empty(&self) -> bool {
        self.queue.lock().unwrap().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_tracks_mutations_with_monotonically_increasing_versions() {
        let sig = Signal::new(42);
        assert_eq!(sig.get_cloned(), 42);
        let v1 = sig.version();

        sig.set(100);
        assert_eq!(sig.get_cloned(), 100);
        assert!(sig.version() > v1);
    }

    #[test]
    fn changed_snapshot_clones_only_on_new_version() {
        let signal = Signal::new(String::from("initial"));
        let (version, value) = signal.get_cloned_if_changed(0).unwrap();
        assert_eq!(value, "initial");
        assert!(signal.get_cloned_if_changed(version).is_none());
        signal.update(|value| value.push_str(" changed"));
        let (next, value) = signal.get_cloned_if_changed(version).unwrap();
        assert!(next > version);
        assert_eq!(value, "initial changed");
        assert_eq!(signal.read(|value| value.len()), value.len());
    }

    #[test]
    fn reusable_drain_preserves_fifo_and_capacity() {
        let bus = ActionBus::new();
        let mut output = Vec::with_capacity(65);
        output.push(999);
        for value in 0..64 {
            bus.send(value);
        }
        let queue_capacity = bus.queue.lock().unwrap().capacity();
        let output_capacity = output.capacity();
        bus.drain_into(&mut output);
        assert_eq!(output[0], 999);
        assert!(output[1..].iter().copied().eq(0..64));
        assert!(bus.is_empty());
        assert_eq!(bus.queue.lock().unwrap().capacity(), queue_capacity);
        for _ in 0..100 {
            output.clear();
            for value in 0..64 {
                bus.send(value);
            }
            bus.drain_into(&mut output);
            assert!(output.iter().copied().eq(0..64));
            assert_eq!(output.capacity(), output_capacity);
            assert_eq!(bus.queue.lock().unwrap().capacity(), queue_capacity);
        }
    }

    #[test]
    fn action_bus_drains_queued_items() {
        let bus = ActionBus::new();
        bus.send("OPEN_FILE");
        bus.send("SAVE_FILE");

        let actions = bus.drain();
        assert_eq!(actions, vec!["OPEN_FILE", "SAVE_FILE"]);
        assert!(bus.is_empty());
    }
}
