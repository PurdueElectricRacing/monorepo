use std::{collections::VecDeque, num};

/// Bounded undo/redo snapshot stack.
#[derive(Clone, Debug)]
pub struct UndoHistory<T> {
    max_depth: num::NonZeroUsize,
    undo_stack: VecDeque<T>,
    redo_stack: VecDeque<T>,
}

impl<T> UndoHistory<T> {
    pub fn new(max_depth: num::NonZeroUsize) -> Self {
        Self {
            max_depth,
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
        }
    }

    pub fn max_depth(&self) -> usize {
        self.max_depth.get()
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Record a state checkpoint before a domain mutation, clearing any redo history.
    pub fn record(&mut self, snapshot: T) {
        if self.undo_stack.len() == self.max_depth.get() {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(snapshot);
        self.redo_stack.clear();
    }

    /// Step back to the most recent checkpoint, saving the current state for redo.
    pub fn undo(&mut self, current: T) -> Option<T> {
        let previous = self.undo_stack.pop_back()?;
        if self.redo_stack.len() == self.max_depth.get() {
            self.redo_stack.pop_front();
        }
        self.redo_stack.push_back(current);
        Some(previous)
    }

    /// Step forward to the most recently undone state, saving the current state for undo.
    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.redo_stack.pop_back()?;
        if self.undo_stack.len() == self.max_depth.get() {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(current);
        Some(next)
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

#[cfg(test)]
mod tests {
    use crate::undo;
    use std::num;

    #[test]
    fn undo_and_redo_round_trip() {
        let mut history = undo::UndoHistory::new(num::NonZeroUsize::new(4).unwrap());
        let mut value = 0;

        history.record(value);
        value = 1;
        history.record(value);
        value = 2;

        value = history.undo(value).unwrap();
        assert_eq!(value, 1);
        value = history.undo(value).unwrap();
        assert_eq!(value, 0);
        assert_eq!(history.undo(value), None);

        value = history.redo(value).unwrap();
        assert_eq!(value, 1);
        value = history.redo(value).unwrap();
        assert_eq!(value, 2);
        assert_eq!(history.redo(value), None);
    }

    #[test]
    fn recording_new_checkpoint_clears_redo_and_evicts_oldest() {
        let mut history = undo::UndoHistory::new(num::NonZeroUsize::new(2).unwrap());

        history.record(10);
        history.record(20);
        history.record(30);

        assert_eq!(history.undo_len(), 2);
        assert_eq!(history.undo(40), Some(30));
        assert!(history.can_redo());

        history.record(31);
        assert!(!history.can_redo());
        assert_eq!(history.undo(32), Some(31));
        assert_eq!(history.undo(31), Some(20));
        assert_eq!(history.undo(20), None);
    }
}
