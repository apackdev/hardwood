//! A tree checked whole against what its pages say of each other, and written again where it is told to be.

#[allow(clippy::wildcard_imports)]
use super::*;

/// The catalog and the trees it names share one walk. Its cache goes away with it.
struct Walk {
    since: Seq,
    again: Seq,
    kept: Kept,
    piece: Bytes,
    last_name: Option<Name>,
}

/// Maximum size of the byte buffer shared by the spill checks and catalog comparisons.
const PIECE: usize = 64 * 1024;

/// What the catalog keeps of a name or separator, prefix included. Keep only this much of the previous one
/// to check the order, even across leaves.
struct Name {
    here: Bytes,
    rest: Option<Spill>,
}

impl Name {
    fn len(&self) -> u64 {
        self.here.len() as u64 + self.rest.map_or(0, |rest| rest.len)
    }

    /// A piece of a long name. A key has at most one run and never a head.
    fn read<F: File>(&self, store: &Store<F>, at: u64, into: &mut [u8]) -> Result<(), Error> {
        let start = usize::try_from(at).unwrap_or(usize::MAX).min(self.here.len());
        let take = (self.here.len() - start).min(into.len());
        into[..take].copy_from_slice(&self.here[start..start + take]);
        if take < into.len() {
            let rest = self.rest.ok_or(Malformed::Reserved)?;
            store.read_spilled(rest.page, at.saturating_sub(self.here.len() as u64), &mut into[take..])?;
        }
        Ok(())
    }

    fn precedes<F: File>(&self, next: &Name, store: &Store<F>, piece: &mut Bytes) -> Result<bool, Error> {
        let here = self.here.len().min(next.here.len());
        let order = self.here[..here].cmp(&next.here[..here]);
        if order != Ordering::Equal {
            return Ok(order.is_lt());
        }
        // Only a tie in the bytes held in the catalog can require looking again at a spill.
        let both = self.len().min(next.len());
        if both > here as u64 {
            piece.resize(PIECE, 0);
            let (left, right) = piece.split_at_mut(PIECE / 2);
            for at in (here as u64..both).step_by(left.len()) {
                let take = (both - at).min(left.len() as u64) as usize;
                self.read(store, at, &mut left[..take])?;
                next.read(store, at, &mut right[..take])?;
                let order = left[..take].cmp(&right[..take]);
                if order != Ordering::Equal {
                    return Ok(order.is_lt());
                }
            }
        }
        Ok(self.len() < next.len())
    }

    fn check<F: File>(
        last: &mut Option<Name>,
        prefix: &[u8],
        key: Part<'_>,
        store: &Store<F>,
        piece: &mut Bytes,
    ) -> Result<(), Error> {
        let next = Name { here: [prefix, key.here].concat(), rest: key.rest };
        if let Some(before) = last {
            rising(before.precedes(&next, store, piece)?)?;
        }
        *last = Some(next);
        Ok(())
    }
}

impl<F: File> Db<F> {
    /// Hold the newest commit's tree to what it says of itself, as a recovery holds a checkpoint's: every page
    /// stamped after `since`, the commit of the checkpoint before it, read against the checksum and the stamp its
    /// parent holds, and every key or value in pages of its own under one against its hash. A page stamped at or
    /// before `since` is not read: that is one interval of writes, and not the whole file.
    ///
    /// # Errors
    ///
    /// What reading a page refuses, which is a page that is not what its parent says: [`Error::Store`] with what
    /// the store found, and [`Error::NotTheTree`].
    pub fn verify(&mut self, since: Seq) -> Result<(), Error> {
        self.verified(since, Seq::NONE)
    }

    /// Write again every page the newest commit reaches that is stamped after `since` and not after `to`, with what it
    /// spills, and what the commit says of the space if the commit is not after `to`: each read back and held to what
    /// its parent says, all of it, whatever this process had believed of it. The bytes are those that are there.
    ///
    /// # Errors
    ///
    /// What a page or a spill that is not what its parent says answers, and what the store refuses.
    pub fn write_again(&mut self, since: Seq, to: Seq) -> Result<(), Error> {
        self.forget();
        self.verified(since, to)?;
        let commit = self.commits[self.commits.len() - 1];
        match commit.space {
            Some(space) => self.write_space_again(space, since, to),
            None => Ok(()),
        }
    }

    fn verified(&mut self, since: Seq, again: Seq) -> Result<(), Error> {
        self.sets_out();
        let commit = self.commits[self.commits.len() - 1];
        let Some(catalog) = commit.catalog else { return Ok(()) };
        let mut walk = Walk { since, again, kept: Kept::new(1), piece: Vec::new(), last_name: None };
        self.verify_under(&catalog.child, commit.height, true, &mut walk)
    }

    /// Every page under a child stamped after `since`, held to what its parent says, with what it spills; and those
    /// not stamped after `again` written again.
    fn verify_under(&mut self, child: &Child, level: u8, catalog: bool, walk: &mut Walk) -> Result<(), Error> {
        if child.stamp <= walk.since {
            return Ok(());
        }
        self.goes_into(1)?;
        let bytes = self.store.page(&mut walk.kept, child.page, Some((child.checksum, child.stamp)))?;
        match (page::Header::read(&bytes)?.kind, level) {
            (Kind::Leaf, 1) => {
                let leaf = Leaf::open(&bytes)?;
                // A catalog entry fits in a cell at every page size.
                if catalog && !leaf.every_value_here() {
                    return Err(Error::NotTheTree(Malformed::Reserved));
                }
                for cell in leaf.cells() {
                    let cell = cell?;
                    if let Some(rest) = cell.key.rest {
                        self.verify_spill(&rest, walk)?;
                    }
                    if catalog {
                        Name::check(&mut walk.last_name, leaf.prefix(), cell.key, &self.store, &mut walk.piece)?;
                        let entry = catalog::Entry::read(cell.value.here)?;
                        if let Some(root) = Under::root(&entry) {
                            self.verify_under(&root.child, entry.height, false, walk)?;
                        }
                    } else if let Some(rest) = cell.value.rest {
                        self.verify_spill(&rest, walk)?;
                    }
                }
            }
            (Kind::Branch, 2..) => {
                let branch = Branch::open(&bytes)?;
                if branch.is_empty() {
                    return Err(Error::NotTheTree(Malformed::Reserved));
                }
                let mut last = None;
                for (nth, entry) in branch.entries().enumerate() {
                    let entry = entry?;
                    if let Some(rest) = entry.key.rest {
                        self.verify_spill(&rest, walk)?;
                    }
                    // The first separator is a fence and is never compared by a search.
                    if catalog && nth > 0 {
                        Name::check(&mut last, branch.prefix(), entry.key, &self.store, &mut walk.piece)?;
                    }
                    self.verify_under(&entry.child, level - 1, catalog, walk)?;
                }
            }
            (Kind::Leaf, _) | (Kind::Head | Kind::Space, 2..) => {
                return Err(Error::NotTheTree(Malformed::NotA(Kind::Branch)));
            }
            (Kind::Branch | Kind::Head | Kind::Space, _) => return Err(Error::NotTheTree(Malformed::NotA(Kind::Leaf))),
        }
        if child.stamp <= walk.again {
            own(&mut self.store)?.write(child.page, &bytes)?;
        }
        Ok(())
    }

    /// The head, if any, occupies a page in addition to the runs. Only the last run can have a partial page.
    fn verify_spill(&mut self, spill: &Spill, walk: &mut Walk) -> Result<(), Error> {
        let size = self.store.page_size() as u64;
        self.goes_into(spill.len.div_ceil(size) + u64::from(spill.head))?;
        if walk.again != Seq::NONE {
            // A spill can be older than its leaf. Write back the very bytes checked.
            let bytes = self.spilled(spill)?;
            return self.write_spilled_again(spill, &bytes);
        }
        // Hash every byte from the file, even when the head carries the state for resuming an append.
        let (runs, _) = self.lying(spill)?;
        let mut hash = Blake3::new();
        let mut left = spill.len;
        let piece = &mut walk.piece;
        if piece.is_empty() {
            piece.resize(PIECE, 0);
        }
        for run in runs {
            let len = left.min(run.pages * size);
            for at in (0..len).step_by(piece.len()) {
                let take = (len - at).min(piece.len() as u64) as usize;
                self.store.read_spilled(run.page, at, &mut piece[..take])?;
                hash.update(&piece[..take]);
            }
            left -= len;
        }
        if left == 0 && hash.finish_128() == spill.hash { Ok(()) } else { Err(Error::NotTheTree(Malformed::Reserved)) }
    }

    /// Write again a value that lies in pages of its own, as it was read: its bytes where they lie, and its head.
    fn write_spilled_again(&mut self, spill: &Spill, bytes: &[u8]) -> Result<(), Error> {
        if !spill.head {
            return Ok(own(&mut self.store)?.write_spilled(spill.page, bytes)?);
        }
        let page = self.head_of(spill)?;
        let (runs, _) = self.lying(spill)?;
        let size = self.store.page_size();
        let mut at = 0;
        for run in &runs {
            let take = (usize::try_from(run.pages).unwrap_or(usize::MAX).saturating_mul(size)).min(bytes.len() - at);
            own(&mut self.store)?.write_spilled(run.page, &bytes[at..at + take])?;
            at += take;
        }
        Ok(own(&mut self.store)?.write(spill.page, &page)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tests::Memory;

    #[test]
    fn catalog_names_are_compared_only_as_far_as_both_reach() {
        let mut store = Store::create(Memory::default(), 4096, *b"a database's own").expect("a store");
        let mut tail = vec![b'x'; 32 * 1024];
        tail.push(b'z');
        let len = tail.len() as u64;
        let page = store.take(len.div_ceil(store.page_size() as u64)).expect("room for the name");
        store.write_spilled(page, &tail).expect("the name is written");
        let rest = Some(Spill { page, len, hash: Blake3::of(&tail), head: false });
        let name = Name { here: b"p".to_vec(), rest };
        let mut piece = Vec::new();

        let prefix = Name { here: b"p".to_vec(), rest: None };
        assert_eq!(prefix.precedes(&name, &store, &mut piece), Ok(true));
        assert!(piece.is_empty(), "a proper prefix needs no spill buffer");
        let inline = Name { here: b"pw".to_vec(), rest: None };
        assert_eq!(inline.precedes(&name, &store, &mut piece), Ok(true));
        assert_eq!(store.read_counts().overflow_bytes, 1, "only the first x is needed");

        // The longer name comes first. At the start of the second piece it still has an x where the other has z.
        let longer = Name { here: b"px".to_vec(), rest };
        let before = store.read_counts();
        assert_eq!(longer.precedes(&name, &store, &mut piece), Ok(true));
        let read = store.read_counts().since(before);
        assert_eq!(read.overflow_bytes, len + len - 1, "one x was inline");
        assert_eq!(read.overflow_reads, 4, "two pieces of each name");
    }

    #[test]
    fn catalog_separators_after_the_first_fence_must_rise() {
        let since = Seq::new(1, 1);
        let stamp = Seq::new(1, 2);
        let verify = |keys: &[u8; 3]| {
            let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("a database");
            let mut bytes = [0; 4096];
            let mut writer = branch::Writer::new(&mut bytes, stamp, &[], 0).expect("a branch");
            // Only the catalog branch is newer than the checkpoint. None of its children is read.
            for key in keys {
                let page = db.store_mut().take(1).expect("a child");
                let child = Child { page, checksum: 0, stamp: since, interval: since, count: 1, hash: [0; 16] };
                let key = Part::whole(core::slice::from_ref(key));
                writer.push(&branch::Entry { key, child, summary: &[] }).expect("room for it");
            }
            let page = db.store_mut().take(1).expect("the root");
            let root = Child { page, checksum: writer.finish(), stamp, interval: stamp, count: 3, hash: [0; 16] };
            db.store_mut().write(page, &bytes).expect("the root is written");
            db.follow(stamp, Some((root, 2)), None).expect("the catalog is two levels high");
            db.verify(since)
        };
        assert_eq!(verify(b"zab"), Ok(()), "the first fence is never compared");
        for keys in [b"abc", b"abb", b"acb"] {
            let expected = if keys[1] < keys[2] { Ok(()) } else { Err(Error::NotTheTree(Malformed::Reserved)) };
            assert_eq!(verify(keys), expected, "{keys:?}");
        }
    }
}
