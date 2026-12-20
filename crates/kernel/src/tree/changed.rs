//! What changed between two commits, and the ranges a reader keeps track of.

#[allow(clippy::wildcard_imports)]
use super::*;

impl<F: File> Db<F> {
    /// Whether the keys of `range` in `tree` may hold other than they held as of commit `since`: no only where they
    /// cannot (`docs/design.md`, Change detection; the model of stamps, `stamps.rs`). A tree made, swapped or named
    /// again since has changed. Otherwise every subtree whose page is stamped no later than `since`, and whose entry's
    /// interval stamp is no later either, is passed over unread, and a leaf that is newer has changed: a leaf is one
    /// unit, and an entry whose interval moved is one unit, so it may say yes for a range that did not change, which
    /// costs a read again and nothing else. No more than that: an entry's interval moves where its keys do, and not
    /// where its page is only written again. A tree that is not there, or has no rows, has no pages to ask: it is
    /// answered by its name's entry in the catalog ([`Db::names_changed_since`]), which holds its root, so that every
    /// commit that changes the tree writes it again, one that makes, drops, renames, swaps, plants or empties it among
    /// them.
    ///
    /// # Errors
    ///
    /// As [`Db::trees`].
    pub fn changed_since(&mut self, at: At, tree: &[u8], range: &Range, since: Seq) -> Result<bool, Error> {
        self.record(Ranges::observe_stamps);
        let asked = self.reading(at, tree, |db, tree| {
            // A tree made since has no page older than that, and the interval of a tree's root is when it was last
            // swapped or named again: what is asked of the root says both.
            match tree.and_then(|tree| tree.root.as_ref().map(|root| (root, tree.height))) {
                Some((root, height)) => db.changed_under(root, height, range, since).map(Some),
                None => Ok(None),
            }
        })?;
        match asked {
            Some(changed) => Ok(changed),
            None => {
                self.names_changed_since(at, &(Bound::Included(tree.to_vec()), Bound::Included(tree.to_vec())), since)
            }
        }
    }

    /// Whether the names of `names` in the catalog may hold other than they held as of commit `since`: no only where
    /// they cannot, asked of the catalog's pages as [`Db::changed_since`] asks a tree's, the catalog being a tree whose
    /// entries are the trees' names. A name's entry holds its tree's root, so a commit that changes the tree in any way
    /// writes it again. What the open write has touched has changed.
    ///
    /// # Errors
    ///
    /// As [`Db::trees`].
    pub fn names_changed_since(&mut self, at: At, names: &Range, since: Seq) -> Result<bool, Error> {
        self.record(|read| {
            read.observe_stamps();
            read.names(names.clone());
        });
        let commit = self.commit_at(at)?;
        if let Some(write) = self.written().filter(|_| at == At::Writing)
            && write.trees.keys().any(|name| names.contains(name))
        {
            return Ok(true);
        }
        // With no catalog there is no tree: one there was at `since` was dropped.
        let Some(catalog) = commit.catalog else { return Ok(true) };
        self.sets_out();
        // The catalog's root's interval is the commit that last had it give way (`Db::build`), as a tree's root's is
        // its swapped: one that gave way since covers names its other entries covered, which its entries do not say.
        self.changed_under(&Node::Page(catalog), commit.height, names, since)
    }

    /// Test a tracked read against this snapshot, including kernel-owned trees and catalog-only
    /// dependencies. Use the tree's own stamps for a name already checked through its keys.
    ///
    /// # Errors
    ///
    /// As [`Db::changed_since`].
    pub fn ranges_changed_since(&mut self, at: At, read: &Ranges, since: Seq) -> Result<bool, Error> {
        if read.is_empty() {
            return Ok(false);
        }
        self.record(Ranges::observe_stamps);
        let here = self.seq(at)?;
        if here == since && at != At::Writing {
            return Ok(false);
        }
        if read.observes_stamps() || here < since {
            return Ok(true);
        }
        for (name, ranges) in read.of_trees() {
            for range in ranges {
                if self.changed_since(at, name, range, since)? {
                    return Ok(true);
                }
            }
        }
        for names in read.of_catalog() {
            if let (Bound::Included(name), Bound::Included(end)) = names
                && name == end
                && read.read_keys(name)
            {
                continue;
            }
            if self.names_changed_since(at, names, since)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn changed_under(&mut self, node: &Node, level: u8, range: &Range, since: Seq) -> Result<bool, Error> {
        let Node::Page(child) = node else {
            // In memory: written by the write that is open, after every commit.
            return Ok(true);
        };
        // The keys the entry covers changed: it is one unit, and what lies under it says nothing of the keys that
        // came to it, which lie past what its pages cover.
        if child.interval > since {
            return Ok(true);
        }
        if child.stamp <= since {
            return Ok(false);
        }
        if level <= 1 {
            return Ok(true);
        }
        self.goes_into(1)?;
        let Node::Branch(entries, _) = self.load(child, level)? else { return Ok(true) };
        let first = match &range.0 {
            Bound::Included(key) | Bound::Excluded(key) => Self::under(&entries, key),
            Bound::Unbounded => 0,
        };
        for (at, (separator, entry)) in entries.iter().enumerate().skip(first) {
            let past = match &range.1 {
                Bound::Included(end) => at > first && separator.as_slice() > end.as_slice(),
                Bound::Excluded(end) => at > first && separator.as_slice() >= end.as_slice(),
                Bound::Unbounded => false,
            };
            if past {
                break;
            }
            if self.changed_under(entry, level - 1, range, since)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether commit `seq` is of the history the open write builds on, the write's own among it: not if a recovery
    /// lost it, and not if it is not made yet. Of the write's epoch that is every commit up to the write, and of one
    /// before it those up to where it ended.
    ///
    /// # Errors
    ///
    /// [`Error::NoWrite`], and what reading where the epochs ended refuses.
    pub fn holds(&mut self, seq: Seq) -> Result<bool, Error> {
        let write = self.written().ok_or(Error::NoWrite)?.seq;
        if seq == Seq::NONE || seq.epoch() == write.epoch() {
            return Ok(seq <= write);
        }
        let ended = |(epoch, place, _): &(u32, u32, u32)| *epoch == seq.epoch() && seq.place() <= *place;
        Ok(self.ends(At::Writing)?.iter().any(ended))
    }

    /// Record from here on what every read touches ([`crate::tracked`]), forgetting what was recorded before.
    pub fn track(&mut self) {
        self.tracking = Some(Ranges::new());
    }

    /// What has been recorded since [`Db::track`], and stop recording: nothing if it was not asked.
    pub fn tracked(&mut self) -> Option<Ranges> {
        self.tracking.take()
    }

    pub(super) fn record(&mut self, what: impl FnOnce(&mut Ranges)) {
        if let Some(ranges) = self.tracking.as_mut() {
            what(ranges);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tests::Memory;

    #[test]
    fn only_a_committed_snapshot_is_fixed_at_its_own_sequence() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        db.put(b"t", b"k", b"old").expect("it is put");
        db.commit().expect("it is committed");
        let held = At::Held(db.hold());
        let since = db.seq(held).expect("the held commit");
        db.track();
        assert_eq!(db.get(held, b"t", b"k"), Ok(Some(b"old".to_vec())));
        let read = db.tracked().expect("the key");

        // Even a check answered by the sequence alone depends on the stamps.
        db.track();
        assert_eq!(db.ranges_changed_since(At::Newest, &read, since), Ok(false));
        let stamps = db.tracked().expect("the check");
        assert!(!stamps.is_empty());
        assert_eq!(db.ranges_changed_since(held, &stamps, since), Ok(false));

        db.begin().expect("it begins");
        let next = db.seq(At::Writing).expect("the write's sequence");
        assert_eq!(db.ranges_changed_since(At::Writing, &read, next), Ok(false));
        db.put(b"t", b"k", b"new").expect("it is put");
        assert_eq!(db.ranges_changed_since(At::Writing, &read, next), Ok(true));
        db.commit().expect("it is committed");
        assert_eq!(db.ranges_changed_since(At::Newest, &stamps, since), Ok(true));
        db.track();
        assert_eq!(db.get(At::Newest, b"t", b"k"), Ok(Some(b"new".to_vec())));
        let later = db.tracked().expect("the later read");
        assert_eq!(db.ranges_changed_since(held, &later, next), Ok(true), "the snapshot predates the read");
        assert_eq!(db.ranges_changed_since(held, &read, since), Ok(false));
    }

    /// A branch's first separator is a fence. The format permits it to differ from the parent's separator.
    /// Even when it sorts past the key asked for, the first child still covers that key.
    #[test]
    fn a_fence_cannot_hide_a_change_in_the_first_leaf() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for key in b'a'..=b'p' {
            db.put(b"t", &[key], &[7; 1000]).expect("it is put");
        }
        db.commit().expect("it is committed");
        let since = db.seq(At::Newest).expect("the first commit");
        db.begin().expect("it begins");
        db.put(b"t", b"a", &[8; 1000]).expect("the first key changes");
        db.commit().expect("it is committed");

        // Keep the committed children and write a copy of the root with just its fence moved to b.
        let newest = db.commit_at(At::Newest).expect("the second commit");
        let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
        let Some(Node::Page(mut root)) = tree.root else { panic!("a committed tree has a page") };
        let bytes = db.store().page(&mut Kept::new(0), root.page, None).expect("the root page");
        let branch = Branch::open(&bytes).expect("a branch");
        assert!(branch.prefix().is_empty());
        assert!(branch.key(1).expect("the next separator").here > &b"b"[..]);
        let mut page = vec![0; bytes.len()];
        let mut writer = branch::Writer::new(&mut page, root.stamp, b"", 0).expect("room for a branch");
        for (index, entry) in branch.entries().enumerate() {
            let mut entry = entry.expect("an entry");
            if index == 0 {
                entry.key.here = b"b";
            }
            writer.push(&entry).expect("room for the entry");
        }
        root.child.checksum = writer.finish();
        root.child.page = db.store_mut().take(1).expect("a page");
        db.store_mut().write(root.page, &page).expect("the branch is written");
        let root = Node::Page(root);
        for end in [Bound::Included(b"a".to_vec()), Bound::Excluded(b"b".to_vec())] {
            let range = (Bound::Unbounded, end);
            db.sets_out();
            assert_eq!(db.changed_under(&root, tree.height, &range, since), Ok(true), "{range:?}");
        }
        let last = (Bound::Included(b"p".to_vec()), Bound::Unbounded);
        db.sets_out();
        assert_eq!(db.changed_under(&root, tree.height, &last, since), Ok(false));
    }
}
