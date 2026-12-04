//! Deterministic Redux Store and Transactional Undo/Redo Manager.
//!
//! Provides unidirectional data flow, pure state reducers, and bounded-capacity
//! snapshot history with zero secondary thrashing.

use std::collections::VecDeque;

/// Type alias for pure state reducers.
pub type Reducer<S, A> = fn(&mut S, &A);
type StateListener<S> = Box<dyn Fn(&S)>;

/// Deterministic Redux store for studio applications.
pub struct Store<S, A> {
    state: S,
    reducer: Reducer<S, A>,
    listeners: Vec<StateListener<S>>,
}

impl<S, A> Store<S, A> {
    pub fn new(initial_state: S, reducer: Reducer<S, A>) -> Self {
        Self {
            state: initial_state,
            reducer,
            listeners: Vec::new(),
        }
    }

    /// Access current immutable state snapshot.
    pub fn state(&self) -> &S {
        &self.state
    }

    /// Dispatches an action, mutating state deterministically via reducer,
    /// and synchronously notifying all registered subscribers.
    pub fn dispatch(&mut self, action: A) {
        (self.reducer)(&mut self.state, &action);
        for listener in &self.listeners {
            listener(&self.state);
        }
    }

    /// Apply a batch in order and notify listeners once with the final state.
    /// An empty batch does not notify. This does not provide rollback.
    pub fn dispatch_batch(&mut self, actions: impl IntoIterator<Item = A>) {
        let mut changed = false;
        for action in actions {
            (self.reducer)(&mut self.state, &action);
            changed = true;
        }
        if changed {
            for listener in &self.listeners {
                listener(&self.state);
            }
        }
    }

    /// Subscribes a listener to state mutation events.
    pub fn subscribe<F>(&mut self, listener: F)
    where
        F: Fn(&S) + 'static,
    {
        self.listeners.push(Box::new(listener));
    }
}

/// Transactional Undo/Redo manager maintaining bounded state snapshot histories.
#[derive(Debug, Clone)]
pub struct UndoManager<S> {
    undo_stack: VecDeque<S>,
    redo_stack: VecDeque<S>,
    max_history: usize,
}

impl<S> UndoManager<S> {
    pub fn new(max_history: usize) -> Self {
        Self {
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            max_history: max_history.max(1),
        }
    }

    /// Records a state snapshot before mutation. Clears the redo stack.
    pub fn record_snapshot(&mut self, snapshot: S) {
        if self.undo_stack.len() >= self.max_history {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(snapshot);
        self.redo_stack.clear();
    }

    /// Restores the previous state snapshot, pushing current state onto redo stack.
    pub fn undo(&mut self, current_state: &mut S) -> bool {
        if let Some(prev) = self.undo_stack.pop_back() {
            self.redo_stack
                .push_back(std::mem::replace(current_state, prev));
            true
        } else {
            false
        }
    }

    /// Re-applies the next state snapshot, pushing current state onto undo stack.
    pub fn redo(&mut self, current_state: &mut S) -> bool {
        if let Some(next) = self.redo_stack.pop_back() {
            self.undo_stack
                .push_back(std::mem::replace(current_state, next));
            true
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_count(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_count(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

/// A reversible, ownership-moving edit. Toggle must be infallible for the
/// document state to which the edit belongs. Clear history after unrelated
/// structural changes that invalidate edit targets.
pub trait ReversibleEdit<S> {
    fn toggle(&mut self, state: &mut S);
}

/// Grouped delta history. Each group is one user operation, not a document clone.
#[derive(Debug, Clone)]
pub struct TransactionHistory<E> {
    undo: VecDeque<Vec<E>>,
    redo: VecDeque<Vec<E>>,
    max_groups: usize,
}
impl<E> TransactionHistory<E> {
    pub fn new(max_groups: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            max_groups: max_groups.max(1),
        }
    }
    pub fn execute<S>(&mut self, state: &mut S, mut edits: Vec<E>)
    where
        E: ReversibleEdit<S>,
    {
        if edits.is_empty() {
            return;
        }
        for edit in &mut edits {
            edit.toggle(state);
        }
        self.record_applied(edits);
    }
    /// Record inverse edits for a gesture already applied to the document.
    pub fn record_applied(&mut self, edits: Vec<E>) {
        if edits.is_empty() {
            return;
        }
        self.redo.clear();
        if self.undo.len() >= self.max_groups {
            self.undo.pop_front();
        }
        self.undo.push_back(edits);
    }
    pub fn undo<S>(&mut self, state: &mut S) -> bool
    where
        E: ReversibleEdit<S>,
    {
        let Some(mut edits) = self.undo.pop_back() else {
            return false;
        };
        for edit in edits.iter_mut().rev() {
            edit.toggle(state);
        }
        self.redo.push_back(edits);
        true
    }
    pub fn redo<S>(&mut self, state: &mut S) -> bool
    where
        E: ReversibleEdit<S>,
    {
        let Some(mut edits) = self.redo.pop_back() else {
            return false;
        };
        for edit in &mut edits {
            edit.toggle(state);
        }
        self.undo.push_back(edits);
        true
    }
    pub fn next_undo(&self) -> Option<&[E]> {
        self.undo.back().map(Vec::as_slice)
    }
    pub fn next_redo(&self) -> Option<&[E]> {
        self.redo.back().map(Vec::as_slice)
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[derive(Debug, Clone, PartialEq)]
    struct AppState {
        counter: i32,
        selected_tool: String,
    }

    enum AppAction {
        Increment,
        Decrement,
        SelectTool(String),
    }

    fn app_reducer(state: &mut AppState, action: &AppAction) {
        match action {
            AppAction::Increment => state.counter += 1,
            AppAction::Decrement => state.counter -= 1,
            AppAction::SelectTool(t) => state.selected_tool = t.clone(),
        }
    }

    #[test]
    fn transaction_group_order_redo_branch_and_capacity() {
        struct Swap(i32);
        impl ReversibleEdit<i32> for Swap {
            fn toggle(&mut self, state: &mut i32) {
                std::mem::swap(state, &mut self.0);
            }
        }
        let mut h = TransactionHistory::new(2);
        let mut state = 0;
        h.execute(&mut state, vec![Swap(1), Swap(2)]);
        assert_eq!(state, 2);
        assert!(h.undo(&mut state));
        assert_eq!(state, 0);
        assert!(h.redo(&mut state));
        assert_eq!(state, 2);
        h.execute(&mut state, vec![Swap(3)]);
        assert!(h.undo(&mut state));
        assert_eq!(state, 2);
        h.execute(&mut state, vec![Swap(4)]);
        assert!(!h.redo(&mut state));
        h.execute(&mut state, vec![Swap(5)]);
        assert_eq!(h.counts(), (2, 0));
        assert!(h.undo(&mut state));
        assert_eq!(state, 4);
        assert!(h.undo(&mut state));
        assert_eq!(state, 2);
        assert!(!h.undo(&mut state));
    }

    #[test]
    fn test_redux_store_dispatch_and_subscription() {
        let initial = AppState {
            counter: 0,
            selected_tool: "Brush".to_string(),
        };
        let mut store = Store::new(initial, app_reducer);

        let notify_count = Arc::new(AtomicUsize::new(0));
        let count_clone = notify_count.clone();
        store.subscribe(move |_state| {
            count_clone.fetch_add(1, Ordering::SeqCst);
        });

        store.dispatch(AppAction::Increment);
        assert_eq!(store.state().counter, 1);
        assert_eq!(notify_count.load(Ordering::SeqCst), 1);

        store.dispatch(AppAction::Decrement);
        assert_eq!(store.state().counter, 0);
        assert_eq!(notify_count.load(Ordering::SeqCst), 2);

        store.dispatch(AppAction::SelectTool("Eraser".to_string()));
        assert_eq!(store.state().selected_tool, "Eraser");
        assert_eq!(notify_count.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn batch_dispatch_notifies_once_and_preserves_order() {
        let mut store = Store::new(0, |state, action: &i32| {
            *state = *state * 10 + *action;
        });
        let observed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let observed_listener = observed.clone();
        store.subscribe(move |state| observed_listener.lock().unwrap().push(*state));
        store.dispatch_batch([1, 2, 3]);
        store.dispatch_batch([]);
        assert_eq!(*store.state(), 123);
        assert_eq!(*observed.lock().unwrap(), vec![123]);
    }

    #[test]
    fn undo_redo_moves_non_clone_state_without_copying_payload() {
        #[derive(Debug)]
        struct Snapshot(Vec<u8>);

        let mut history = UndoManager::new(2);
        let mut current = Snapshot(vec![7; 4096]);
        let current_ptr = current.0.as_ptr();
        let previous = Snapshot(vec![3; 4096]);
        let previous_ptr = previous.0.as_ptr();
        history.record_snapshot(previous);
        assert!(history.undo(&mut current));
        assert_eq!(current.0.as_ptr(), previous_ptr);
        assert_eq!(current.0[0], 3);
        assert!(history.redo(&mut current));
        assert_eq!(current.0.as_ptr(), current_ptr);
        assert_eq!(current.0[0], 7);
    }

    #[test]
    fn test_undo_manager_lifecycle() {
        let mut undo_mgr = UndoManager::<AppState>::new(5);
        let mut current = AppState {
            counter: 0,
            selected_tool: "Select".to_string(),
        };

        // Snapshot 1
        undo_mgr.record_snapshot(current.clone());
        current.counter = 10;

        // Snapshot 2
        undo_mgr.record_snapshot(current.clone());
        current.counter = 20;

        assert_eq!(current.counter, 20);
        assert!(undo_mgr.can_undo());
        assert!(!undo_mgr.can_redo());

        // Undo to 10
        assert!(undo_mgr.undo(&mut current));
        assert_eq!(current.counter, 10);
        assert!(undo_mgr.can_redo());

        // Undo to 0
        assert!(undo_mgr.undo(&mut current));
        assert_eq!(current.counter, 0);

        // Redo to 10
        assert!(undo_mgr.redo(&mut current));
        assert_eq!(current.counter, 10);

        // Redo to 20
        assert!(undo_mgr.redo(&mut current));
        assert_eq!(current.counter, 20);
        assert!(!undo_mgr.can_redo());
    }

    #[test]
    fn test_undo_manager_capacity_limit() {
        let mut undo_mgr = UndoManager::<i32>::new(3);
        let mut state = 0;

        for i in 1..=5 {
            undo_mgr.record_snapshot(state);
            state = i;
        }

        assert_eq!(undo_mgr.undo_count(), 3);
    }
}
