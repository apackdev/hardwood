//! A branch a write passes through, held as the page it was read from and the children the write read under it (W39;
//! design.md, "A branch a write passes through is its page").
//!
//! A write that changes a row goes down through a branch of some hundred and fifty entries to change one child of
//! it. Held entry by entry, the branch was a separator and a node for each of them, made when it was read and gone
//! over by every pass of the commit. Held so, it is the page the store read, by a count of references, and a node
//! for each child the write read into memory, by which entry of the page the child is under: a key's entry is found
//! by halving over the page's separators where they lie, and the commit goes over the children read. Every other
//! entry is the page its entry names, which the write has as it was.
//!
//! The page is one a read holds to its structure, which whoever makes one of these has seen to, of an entry or more,
//! none of whose separators goes on elsewhere, which [`Over::of`] sees to: so every entry of it is read where it
//! lies and none is refused, and the branch written again with each child
//! read come to one page is a copy of the page with those entries written over (`branch::write_over_at`). What
//! changes a branch's entries makes it entries in memory first ([`Over::entries`]), as a leaf held as bytes is made
//! rows: a range cut out of it, a join, a child that comes to nothing or to more than one page.

#[allow(clippy::wildcard_imports)]
use super::*;

/// Why no entry of the page is refused: [`Over::of`] read each, and the page is not written while it is held.
const HELD: &str = "each entry of a branch held as its page was read where it was made so";

/// A separator of the page goes on nowhere, so nothing is asked for its rest.
fn nowhere(_: &Spill) -> Result<Bytes, Malformed> {
    Err(Malformed::Reserved)
}

/// A branch as its page, and the children read under it.
#[derive(Clone, Debug)]
pub(super) struct Over {
    page: Rc<[u8]>,
    /// What its parent said of the page when it was read: how many keys are under it and what they hash to among
    /// the rest, which are what its entries say of their children, summed.
    child: Child,
    /// The children the write has read into memory, each by which entry of the page it is under, in order.
    read: Vec<(u16, Node)>,
}

impl Over {
    /// The branch `page` is, nothing read under it, with what its parent says is under it. None, of a page with no
    /// entry, which no writer lays and a file made elsewhere could hold; with a separator that goes on elsewhere;
    /// or with an entry that is none: none of the three is held so.
    ///
    /// Each entry is read here, once, and nothing after this refuses one. A page held to its structure has been
    /// read so before, but a page this store laid is believed well formed with no pass over it (W26), and one
    /// rewritten beneath the store, to the checksum and the stamp laid, comes this far: it is left to whoever
    /// reads its entries one by one, who refuses it.
    pub(super) fn of(page: Rc<[u8]>, child: &Child) -> Option<Over> {
        let branch = Branch::open(&page).ok()?;
        let whole_here = branch.entries().all(|entry| entry.is_ok_and(|entry| entry.key.rest.is_none()));
        if branch.is_empty() || !whole_here {
            return None;
        }
        Some(Over { page, child: *child, read: Vec::new() })
    }

    /// What its parent said of the page when it was read.
    pub(super) fn child(&self) -> &Child {
        &self.child
    }

    /// How many keys were under the page and what they hashed to, as its parent said.
    pub(super) fn said(&self) -> (u64, u128) {
        (self.child.count, u128::from_le_bytes(self.child.hash))
    }

    /// What the page says of every child, in order: what it names, none of its separators going on elsewhere.
    pub(super) fn children(&self) -> Vec<Child> {
        self.branch().entries().map(|entry| entry.expect(HELD).child).collect()
    }

    /// Whether its first separator, its fence, is `fence`.
    pub(super) fn fenced_by(&self, fence: &[u8]) -> bool {
        let branch = self.branch();
        let here = branch.entry(0).expect(HELD).key.here;
        fence.strip_prefix(branch.prefix()) == Some(here)
    }

    fn branch(&self) -> Branch<'_> {
        Branch::open(&self.page).expect(HELD)
    }

    /// The page it was read from.
    pub(super) fn page(&self) -> &Rc<[u8]> {
        &self.page
    }

    /// How many entries it has: its page's.
    pub(super) fn len(&self) -> usize {
        self.branch().len()
    }

    /// How many bytes of a page it takes: what its page takes, which is what [`weight`] makes of its entries.
    pub(super) fn weight(&self) -> usize {
        self.branch().used()
    }

    /// Which entry a key is under: the last whose separator is not past it, and the first if none. The first's
    /// separator is the branch's fence, and not looked at.
    ///
    /// `ordered` counts the prefix the key is set against, and `separators` each separator the key is ordered
    /// against where it lies in the page.
    pub(super) fn under(&self, key: &[u8], ordered: &mut u64, separators: &mut u64) -> usize {
        let branch = self.branch();
        let past = cells::past(branch.prefix(), key, ordered);
        let order = |nth: usize| {
            *separators += 1;
            cells::order_past(&past, &branch.key(nth + 1)?, nowhere)
        };
        cells::below(branch.len().saturating_sub(1), true, order).expect(HELD)
    }

    /// What the page says of the child under an entry.
    pub(super) fn says(&self, nth: usize) -> Under {
        let entry = self.branch().entry(nth).expect(HELD);
        Under::new(entry.child, entry.summary)
    }

    /// The separators of the entries read, whole, one after another: what [`Over::separator_read`] is given. No
    /// bytes, where the page's separators share none: each is then whole where it lies in the page.
    pub(super) fn separators_read(&self) -> Vec<u8> {
        let branch = self.branch();
        let prefix = branch.prefix();
        if prefix.is_empty() {
            return Vec::new();
        }
        let here = |at: &u16| branch.entry(usize::from(*at)).expect(HELD).key.here;
        let all: usize = self.read.iter().map(|(at, _)| prefix.len() + here(at).len()).sum();
        let mut keys = Vec::with_capacity(all);
        for (at, _) in &self.read {
            keys.extend_from_slice(prefix);
            keys.extend_from_slice(here(at));
        }
        keys
    }

    /// The separator of an entry read, whole, and no copy of it: where it lies in the page, or in `keys`, which
    /// [`Over::separators_read`] made, from `from` on, which is moved past it. Asked of each entry read, in order.
    pub(super) fn separator_read<'a>(&'a self, nth: usize, keys: &'a [u8], from: &mut usize) -> &'a [u8] {
        let page: &'a [u8] = &self.page;
        let branch = Branch::open(page).expect(HELD);
        let here = branch.entry(nth).expect(HELD).key.here;
        if branch.prefix().is_empty() {
            return here;
        }
        let begins = *from;
        *from += branch.prefix().len() + here.len();
        &keys[begins..*from]
    }

    /// The child the write read under an entry, if it read one.
    pub(super) fn at(&self, nth: usize) -> Option<&Node> {
        let found = self.read.binary_search_by_key(&nth, |(at, _)| usize::from(*at));
        found.ok().map(|place| &self.read[place].1)
    }

    /// The child under an entry, to be changed: the one read, or the page the entry names, which whoever changes it
    /// reads into memory where it now is.
    pub(super) fn child_mut(&mut self, nth: usize) -> &mut Node {
        let place = match self.read.binary_search_by_key(&nth, |(at, _)| usize::from(*at)) {
            Ok(place) => place,
            Err(place) => {
                let under = self.says(nth);
                self.read.insert(place, (nth as u16, Node::Page(under)));
                place
            }
        };
        &mut self.read[place].1
    }

    /// The children read, each by which entry it is under, in order.
    pub(super) fn read(&self) -> &[(u16, Node)] {
        &self.read
    }

    /// The children read, to be changed.
    pub(super) fn read_mut(&mut self) -> impl Iterator<Item = (usize, &mut Node)> {
        self.read.iter_mut().map(|(at, node)| (usize::from(*at), node))
    }

    /// What the page says of each child the write did not read, by which entry it is under, in order.
    pub(super) fn unread(&self) -> impl Iterator<Item = (usize, Under)> + '_ {
        let mut read = self.read.iter().map(|(at, _)| usize::from(*at)).peekable();
        (0..self.len()).filter(move |nth| read.next_if_eq(nth).is_none()).map(|nth| (nth, self.says(nth)))
    }

    /// Whether the separator of an entry is `key`.
    pub(super) fn begins_at(&self, nth: usize, key: &[u8]) -> bool {
        let branch = self.branch();
        key.strip_prefix(branch.prefix()) == Some(branch.entry(nth).expect(HELD).key.here)
    }

    /// Every separator of the page, whole, in one buffer, and what the page says of the child under each.
    pub(super) fn separators(&self) -> Vec<(Sep, Under)> {
        let branch = self.branch();
        let mut keys: Vec<u8> = Vec::with_capacity(self.page.len());
        let mut ends: Vec<(u32, Under)> = Vec::with_capacity(branch.len());
        for entry in branch.entries() {
            let entry = entry.expect(HELD);
            keys.extend_from_slice(branch.prefix());
            keys.extend_from_slice(entry.key.here);
            ends.push((keys.len() as u32, Under::new(entry.child, entry.summary)));
        }
        let keys = Rc::new(keys);
        let mut from = 0;
        let separators = ends.into_iter().map(|(to, under)| {
            let separator = Sep::Read(Rc::clone(&keys), from, to);
            from = to;
            (separator, under)
        });
        separators.collect()
    }

    /// The branch entry by entry: every separator whole, in one buffer, and under each the child read or the page its
    /// entry names. What a branch read from the page entry by entry is, with the children read where the pages were.
    pub(super) fn entries(&self) -> Vec<(Sep, Node)> {
        let mut read = self.read.iter().peekable();
        let entries = self.separators().into_iter().enumerate().map(|(nth, (separator, under))| {
            let node = match read.next_if(|(at, _)| usize::from(*at) == nth) {
                Some((_, node)) => node.clone(),
                None => Node::Page(under),
            };
            (separator, node)
        });
        entries.collect()
    }
}
