//! The latest changes of a document, for consumers that keep results derived from it.
//!
//! Readers ask for the changes since the epoch they last saw, so several can share the log.
//! It is bounded: a reader that is too far behind has to look at the whole document again.
use crate::NodeKey;
use html5ever::QualName;
use std::collections::VecDeque;

const CAPACITY: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeKind {
    /// Children were added, removed or moved.
    Children,
    /// The data of a text or comment node.
    Text,
    /// The attribute with this local name. The old value is known for `class` and `id`.
    Attribute(Box<str>, Option<Box<str>>),
    /// Several attributes at once.
    Attributes,
}

impl ChangeKind {
    /// Values other than classes and ids can be long, and nobody asks for them.
    pub(crate) fn attribute(name: &QualName, old: Option<String>) -> Self {
        let keep = matches!(&*name.local, "class" | "id");
        let old = keep.then(|| old.unwrap_or_default().into_boxed_str());
        Self::Attribute((*name.local).into(), old)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub key: NodeKey,
    pub kind: ChangeKind,
}

#[derive(Debug, Default)]
pub(crate) struct ChangeLog {
    /// Changes with the epoch they led to, oldest first.
    entries: VecDeque<(u64, Change)>,
    /// The epoch of the latest change that was dropped.
    dropped: u64,
}

impl ChangeLog {
    pub(crate) fn push(&mut self, epoch: u64, change: Change) {
        if self.entries.len() == CAPACITY
            && let Some((epoch, _)) = self.entries.pop_front()
        {
            self.dropped = epoch;
        }
        self.entries.push_back((epoch, change));
    }

    /// The changes after `epoch`, or `None` if some are not known any more.
    pub(crate) fn since(&self, epoch: u64) -> Option<impl Iterator<Item = &Change>> {
        let start = self.entries.partition_point(|(at, _)| *at <= epoch);
        (epoch >= self.dropped).then(|| self.entries.range(start..).map(|(_, change)| change))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_gets_what_it_missed_or_nothing() {
        let mut log = ChangeLog::default();
        let change = Change {
            key: NodeKey::from_u64(1),
            kind: ChangeKind::Text,
        };
        for epoch in 1..=CAPACITY as u64 + 2 {
            log.push(epoch, change.clone());
        }
        assert!(log.since(1).is_none());
        assert_eq!(log.since(2).unwrap().count(), CAPACITY);
        assert_eq!(log.since(CAPACITY as u64).unwrap().count(), 2);
        assert_eq!(log.since(CAPACITY as u64 + 2).unwrap().count(), 0);
    }
}
