use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::model::NodeId;

/// One reversible removal mark. Marks never delete anything; they only feed Review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub node_id: NodeId,
    pub path: PathBuf,
    pub size: u64,
    pub apparent: u64,
    pub files: u64,
    pub is_dir: bool,
}

impl Mark {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Marks {
    items: BTreeMap<PathBuf, Mark>,
}

/// What happened to a mark request. The app turns this into a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkOutcome {
    Marked,
    Unmarked,
    AlreadyMarked,
    NotMarked,
    /// The node is the scan root and can never be removed.
    Root,
    /// Aggregate tiles are not real nodes.
    Aggregate,
    /// A parent folder is already marked.
    ParentMarked(PathBuf),
    /// Marking this folder removed `removed` descendant marks.
    ReplacedDescendants(usize),
}

impl Marks {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn get(&self, path: &Path) -> Option<&Mark> {
        self.items.get(path)
    }

    pub fn contains_path(&self, path: &Path) -> bool {
        self.items.contains_key(path)
    }

    pub fn contains_node(&self, node_id: NodeId) -> bool {
        self.items.values().any(|mark| mark.node_id == node_id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Mark> {
        self.items.values()
    }

    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.items.keys()
    }

    pub fn total_size(&self) -> u64 {
        self.items.values().map(|mark| mark.size).sum()
    }

    pub fn total_files(&self) -> u64 {
        self.items.values().map(|mark| mark.files).sum()
    }

    /// Has this mark been removed from the filesystem already?
    pub fn mark(&mut self, mark: Mark, is_root: bool) -> MarkOutcome {
        if is_root {
            return MarkOutcome::Root;
        }
        if let Some(parent) = self
            .items
            .keys()
            .find(|existing| mark.path.starts_with(existing) && **existing != mark.path)
        {
            return MarkOutcome::ParentMarked(parent.clone());
        }
        // Marking a folder replaces any marked descendants.
        let descendants: Vec<PathBuf> = self
            .items
            .keys()
            .filter(|existing| existing.starts_with(&mark.path) && **existing != mark.path)
            .cloned()
            .collect();
        let removed = descendants.len();
        for path in descendants {
            self.items.remove(&path);
        }
        if self.items.contains_key(&mark.path) {
            self.items.insert(mark.path.clone(), mark);
            return MarkOutcome::AlreadyMarked;
        }
        self.items.insert(mark.path.clone(), mark);
        if removed > 0 {
            MarkOutcome::ReplacedDescendants(removed)
        } else {
            MarkOutcome::Marked
        }
    }

    pub fn unmark(&mut self, path: &Path) -> MarkOutcome {
        if self.items.remove(path).is_some() {
            MarkOutcome::Unmarked
        } else {
            MarkOutcome::NotMarked
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Remove marks whose paths were removed successfully, keeping the rest for a retry.
    pub fn retain_removed(&mut self, removed: &[PathBuf]) {
        for path in removed {
            self.items.remove(path);
        }
    }

    /// Remove every mark inside `path` (used after a subtree deletion).
    pub fn remove_subtree(&mut self, path: &Path) {
        self.items.retain(|existing, _| !existing.starts_with(path));
    }

    pub fn reviewable(&self) -> Vec<Mark> {
        self.items.values().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(path: &str, size: u64) -> Mark {
        Mark {
            node_id: (path.len() * 7) as NodeId,
            path: PathBuf::from(path),
            size,
            apparent: size,
            files: 1,
            is_dir: true,
        }
    }

    #[test]
    fn mark_and_unmark() {
        let mut marks = Marks::default();
        assert_eq!(marks.mark(mark("/a", 10), false), MarkOutcome::Marked);
        assert_eq!(
            marks.mark(mark("/a", 10), false),
            MarkOutcome::AlreadyMarked
        );
        assert_eq!(marks.unmark(Path::new("/a")), MarkOutcome::Unmarked);
        assert_eq!(marks.unmark(Path::new("/a")), MarkOutcome::NotMarked);
        assert!(marks.is_empty());
    }

    #[test]
    fn root_cannot_be_marked() {
        let mut marks = Marks::default();
        assert_eq!(marks.mark(mark("/a", 10), true), MarkOutcome::Root);
        assert!(marks.is_empty());
    }

    #[test]
    fn child_under_marked_parent_is_rejected() {
        let mut marks = Marks::default();
        marks.mark(mark("/a", 10), false);
        assert_eq!(
            marks.mark(mark("/a/b", 5), false),
            MarkOutcome::ParentMarked(PathBuf::from("/a"))
        );
    }

    #[test]
    fn sibling_with_common_prefix_is_not_a_child() {
        let mut marks = Marks::default();
        marks.mark(mark("/foo", 10), false);
        assert_eq!(marks.mark(mark("/foobar", 5), false), MarkOutcome::Marked);
        assert_eq!(marks.len(), 2);
    }

    #[test]
    fn marking_parent_removes_descendants() {
        let mut marks = Marks::default();
        marks.mark(mark("/a/b", 5), false);
        marks.mark(mark("/a/c", 6), false);
        assert_eq!(
            marks.mark(mark("/a", 11), false),
            MarkOutcome::ReplacedDescendants(2)
        );
        assert_eq!(marks.len(), 1);
        assert!(marks.contains_path(Path::new("/a")));
    }

    #[test]
    fn totals_and_review_order_are_deterministic() {
        let mut marks = Marks::default();
        marks.mark(mark("/z", 3), false);
        marks.mark(mark("/a", 4), false);
        assert_eq!(marks.total_size(), 7);
        assert_eq!(marks.total_files(), 2);
        let order: Vec<_> = marks.iter().map(|mark| mark.path.clone()).collect();
        assert_eq!(order, vec![PathBuf::from("/a"), PathBuf::from("/z")]);
    }

    #[test]
    fn retain_removed_keeps_failures() {
        let mut marks = Marks::default();
        marks.mark(mark("/a", 1), false);
        marks.mark(mark("/b", 1), false);
        marks.retain_removed(&[PathBuf::from("/a")]);
        assert_eq!(marks.len(), 1);
        assert!(marks.contains_path(Path::new("/b")));
    }
}
