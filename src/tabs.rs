//! Tabs: each tab owns a split-pane tree and remembers which pane has focus.

use crate::layout::{Axis, Node, PaneId};

pub struct Tab {
    pub root: Node,
    pub focused: PaneId,
    /// Name set by the user; `None` shows the shell's own title.
    pub name: Option<String>,
}

impl Tab {
    pub fn new(pane: PaneId) -> Self {
        Self { root: Node::Leaf(pane), focused: pane, name: None }
    }

    pub fn split(&mut self, axis: Axis, new_pane: PaneId) {
        if self.root.split(self.focused, axis, new_pane) {
            self.focused = new_pane;
        }
    }

    /// Remove a pane. Returns `false` if the tab is now empty.
    pub fn remove(&mut self, pane: PaneId) -> bool {
        let root = std::mem::replace(&mut self.root, Node::Leaf(0));
        match root.remove(pane) {
            Some(root) => {
                if !root.contains(self.focused) {
                    self.focused = root.first_leaf();
                }
                self.root = root;
                true
            }
            None => false,
        }
    }
}

pub struct Tabs {
    pub list: Vec<Tab>,
    pub active: usize,
}

impl Tabs {
    pub fn new() -> Self {
        Self { list: Vec::new(), active: 0 }
    }

    pub fn push(&mut self, tab: Tab) {
        self.list.push(tab);
        self.active = self.list.len() - 1;
    }

    pub fn active(&self) -> Option<&Tab> {
        self.list.get(self.active)
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.list.get_mut(self.active)
    }

    pub fn next(&mut self) {
        if !self.list.is_empty() {
            self.active = (self.active + 1) % self.list.len();
        }
    }

    pub fn prev(&mut self) {
        if !self.list.is_empty() {
            self.active = (self.active + self.list.len() - 1) % self.list.len();
        }
    }

    pub fn goto(&mut self, i: usize) {
        if i < self.list.len() {
            self.active = i;
        }
    }

    /// Remove a pane from whichever tab holds it; drops the tab if it empties.
    pub fn remove_pane(&mut self, pane: PaneId) {
        let Some(i) = self.list.iter().position(|t| t.root.contains(pane)) else { return };
        if !self.list[i].remove(pane) {
            self.list.remove(i);
            if self.active > i || self.active >= self.list.len() {
                self.active = self.active.saturating_sub(1);
            }
        }
    }

    pub fn all_panes(&self, tab: usize) -> Vec<PaneId> {
        self.list.get(tab).map(|t| t.root.leaves()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_lifecycle() {
        let mut tabs = Tabs::new();
        tabs.push(Tab::new(1));
        tabs.push(Tab::new(2));
        tabs.active_mut().unwrap().split(Axis::Horizontal, 3);
        assert_eq!(tabs.active().unwrap().focused, 3);
        tabs.remove_pane(3);
        assert_eq!(tabs.active().unwrap().focused, 2);
        tabs.next();
        assert_eq!(tabs.active, 0);
        tabs.prev();
        assert_eq!(tabs.active, 1);
        tabs.remove_pane(2);
        assert_eq!(tabs.list.len(), 1);
        assert_eq!(tabs.active, 0);
        tabs.remove_pane(1);
        assert!(tabs.list.is_empty());
    }
}
