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
use super::cells::Past;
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
    /// How many bytes every separator but the first's begins with alike, past the page's prefix: the first's is
    /// the branch's fence, which a key is not looked for against, and under a fence of no bytes it shares nothing
    /// with the rest, so the page's prefix is of no bytes whatever the rest share.
    shared: u16,
    /// What a key is looked for among with the page not read (W41): those shared bytes, and then for each
    /// separator but the first's, in their order, the first eight bytes it has past them as a number
    /// ([`cells::head`]), eight bytes each as the machine holds a number. One run of bytes, asked for once.
    sought: Vec<u8>,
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
        let len = branch.len();
        if len == 0 {
            return None;
        }
        // The separators are in order, so what the second and the last begin with alike every one between does.
        let shared = match len {
            1 => 0,
            _ => {
                let (second, last) = (branch.key(1).ok()?.here, branch.key(len - 1).ok()?.here);
                second.iter().zip(last).take_while(|(one, other)| one == other).count()
            }
        };
        let mut sought = Vec::with_capacity(shared + 8 * (len - 1));
        for (nth, entry) in branch.entries().enumerate() {
            let key = entry.ok()?.key;
            if key.rest.is_some() {
                return None;
            }
            match nth {
                0 => {}
                1 => {
                    sought.extend_from_slice(&key.here[..shared]);
                    sought.extend_from_slice(&cells::head(&key.here[shared..]).to_ne_bytes());
                }
                // A page whose separators are not in order is no page a writer lays: one of them may be shorter
                // than what the second and the last share, and is then as one that ends there.
                _ => sought.extend_from_slice(&cells::head(key.here.get(shared..).unwrap_or(&[])).to_ne_bytes()),
            }
        }
        let shared = u16::try_from(shared).ok()?;
        Some(Over { page, child: *child, read: Vec::new(), shared, sought })
    }

    /// The bytes held beside the page for a key to be looked for among: what a write that holds it has brought
    /// into memory beyond the page.
    pub(super) fn beside(&self) -> usize {
        self.sought.len()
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
    ///
    /// The page is read only where the first eight bytes of a separator, past what the separators share, are the
    /// key's too: the key is set against the page's prefix, then against what the separators share, and its next
    /// eight bytes as a number against each separator's, every one of them and with no branch taken on any. The
    /// separators whose number is less are before the key and those whose number is more are past it
    /// ([`cells::head`]); those with the key's number, if there are any, are ordered against it where they lie.
    pub(super) fn under(&self, key: &[u8], ordered: &mut u64, separators: &mut u64) -> usize {
        let branch = self.branch();
        let (begins, heads) = self.sought.split_at(usize::from(self.shared));
        let last = heads.len() / 8;
        let past = cells::past(branch.prefix(), key, ordered);
        let left = match past {
            Past::Rest(left) => left,
            // Every separator is before the key, or every one is past it.
            Past::Every(Ordering::Less) => return last,
            Past::Every(_) => return 0,
        };
        let common = begins.len().min(left.len());
        match begins[..common].cmp(&left[..common]) {
            // The key ends within what the separators share: every one of them goes on past it.
            Ordering::Equal if left.len() < begins.len() => return 0,
            Ordering::Equal => {}
            Ordering::Less => return last,
            Ordering::Greater => return 0,
        }
        let sought = cells::head(&left[begins.len()..]);
        let (mut before, mut upto) = (0, 0);
        for head in heads.as_chunks::<8>().0 {
            let head = u64::from_ne_bytes(*head);
            before += usize::from(head < sought);
            upto += usize::from(head <= sought);
        }
        if before == upto {
            return before;
        }
        // Those between have the key's number: ordered against it where they lie, by halving.
        let order = |nth: usize| {
            *separators += 1;
            cells::order_past(&past, &branch.key(before + nth + 1)?, nowhere)
        };
        before + cells::below(upto - before, true, order).expect(HELD)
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
