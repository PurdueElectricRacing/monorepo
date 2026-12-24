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
