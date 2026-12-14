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
use core::cell::Cell;
use core::hint;

/// Why no entry of the page is refused: [`Over::of`] read each, and the page is not written while it is held.
const HELD: &str = "each entry of a branch held as its page was read where it was made so";

/// A separator of the page goes on nowhere, so nothing is asked for its rest.
fn nowhere(_: &Spill) -> Result<Bytes, Malformed> {
    Err(Malformed::Reserved)
}

/// Where in `page` a run of its bytes lies, and how many bytes it is.
fn lies(page: &[u8], run: &[u8]) -> Option<(u16, u16)> {
    let at = run.as_ptr().addr().checked_sub(page.as_ptr().addr())?;
    Some((u16::try_from(at).ok()?, u16::try_from(run.len()).ok()?))
}

/// The run of `page` that [`lies`] said lies there.
fn within(page: &[u8], (at, len): (u16, u16)) -> &[u8] {
    &page[usize::from(at)..usize::from(at) + usize::from(len)]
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
    /// Where in the page its prefix lies, and how many bytes it is.
    prefix: (u16, u16),
    /// Where in the page lies what every separator but the first's begins with alike past that prefix, and how
    /// many bytes it is: the first's is the branch's fence, which a key is not looked for against, and under a
    /// fence of no bytes it shares nothing with the rest, so the page's prefix is of no bytes whatever the rest
    /// share.
    shared: (u16, u16),
    /// For each separator but the first's, in their order: the first eight bytes it has past what they share, as
    /// a number ([`cells::head`]) with its lowest bit set, once a search has looked at it, and nothing until one
    /// has (W41). A key is looked for among these, and a separator is read where it lies once, by the first
    /// search that comes to it. A write's bound counts a branch in memory as a page whatever it is held as, and
    /// counts none of this.
    ///
    /// They are of the page, which no copy of the branch changes: a copy, which the first change under the branch
    /// after a savepoint makes, shares them by a count of references, asks for none and copies none, and a number
    /// a search under one copy made is there for a search under any.
    numbers: Rc<[Cell<u64>]>,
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
        let whole_here = branch.entries().all(|entry| entry.is_ok_and(|entry| entry.key.rest.is_none()));
        if len == 0 || !whole_here {
            return None;
        }
        // The separators are in order, so what the second and the last begin with alike every one between does.
        let shared = if len < 2 {
            (0, 0)
        } else {
            let (second, last) = (branch.key(1).ok()?.here, branch.key(len - 1).ok()?.here);
            lies(&page, &second[..second.iter().zip(last).take_while(|(one, other)| one == other).count()])?
        };
        let prefix = lies(&page, branch.prefix())?;
        let numbers = (1..len).map(|_| Cell::new(0)).collect();
        Some(Over { page, child: *child, read: Vec::new(), prefix, shared, numbers })
    }

    /// TRIAL: what a search has learned of the page.
    pub(super) fn known(&self) -> crate::store::Known {
        (self.prefix, self.shared, Rc::clone(&self.numbers))
    }

    /// TRIAL: the branch `page` is, of which this is known.
    pub(super) fn of_known(page: Rc<[u8]>, child: &Child, known: crate::store::Known) -> Over {
        Over { page, child: *child, read: Vec::new(), prefix: known.0, shared: known.1, numbers: known.2 }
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
        let (prefix, here) = (branch.prefix(), branch.key(0).expect(HELD).here);
        // The page's prefix and then what the first entry has: each against as much of the fence, with nothing
        // called for either (W42).
        fence.len() == prefix.len() + here.len() && {
            let (begins, rest) = fence.split_at(prefix.len());
            cells::order_alike(prefix, begins).is_eq() && cells::order_alike(here, rest).is_eq()
        }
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
    /// `ordered` counts the prefix the key is set against, and `separators` each separator read where it lies in
    /// the page, for its number or to be ordered against the key.
    ///
    /// The key is set against the page's prefix, then against what the separators share, and its next eight bytes
    /// as a number are looked for among the separators' numbers by halving. A separator whose number is less is
    /// before the key and one whose number is more is past it ([`cells::head`]; the lowest bit set in both leaves
    /// that so, and makes alike two that differ in that bit alone). A separator is read where it lies in the page
    /// for its number, by the first search that comes to it and by none after, and to be ordered against a key
    /// whose number is its own.
    pub(super) fn under(&self, key: &[u8], ordered: &mut u64, separators: &mut u64) -> usize {
        let last = self.numbers.len();
        let past = cells::past(within(&self.page, self.prefix), key, ordered);
        let left = match past {
            Past::Rest(left) => left,
            // Every separator is before the key, or every one is past it.
            Past::Every(Ordering::Less) => return last,
            Past::Every(_) => return 0,
        };
        let begins = within(&self.page, self.shared);
        let common = begins.len().min(left.len());
        match cells::order_alike(&begins[..common], &left[..common]) {
            // The key ends within what the separators share: every one of them goes on past it.
            Ordering::Equal if left.len() < begins.len() => return 0,
            Ordering::Equal => {}
            Ordering::Less => return last,
            Ordering::Greater => return 0,
        }
        if last == 0 {
            return 0;
        }
        let sought = cells::head(&left[begins.len()..]) | 1;
        // The number of the separator after the `nth`, read from the page if no search has come to it.
        let mut opened = None;
        let mut read = 0;
        let mut number = |nth: usize| match self.numbers[nth].get() {
            0 => {
                read += 1;
                let here = opened.get_or_insert_with(|| self.branch()).key(nth + 1).expect(HELD).here;
                // A page whose separators are not in order is no page a writer lays: one of them may be shorter
                // than what the second and the last share, and is then as one that ends there.
                let number = cells::head(here.get(begins.len()..).unwrap_or(&[])) | 1;
                self.numbers[nth].set(number);
                number
            }
            number => number,
        };
        // How many numbers are less than the key's: each half looked at is the half the one before left. Which half
        // is next is no branch taken: nothing says beforehand which way a key lies of a number, and a branch
        // guessed wrong half the time costs more than every look of the search does.
        let (mut before, mut among) = (0, last);
        while among > 1 {
            let half = among / 2;
            before = hint::select_unpredictable(number(before + half) < sought, before + half, before);
            among -= half;
        }
        before += usize::from(number(before) < sought);
        if before == last || number(before) != sought {
            *separators += read;
            return before;
        }
        // And up to which the numbers are the key's: those are ordered against it where they lie, by halving.
        let (mut same, mut among) = (before, last - before);
        while among > 1 {
            let half = among / 2;
            if number(same + half) == sought {
                same += half;
            }
            among -= half;
        }
        *separators += read;
        let branch = opened.unwrap_or_else(|| self.branch());
        let order = |nth: usize| {
            *separators += 1;
            cells::order_past(&past, &branch.key(before + nth + 1)?, nowhere)
        };
        before + cells::below(same + 1 - before, true, order).expect(HELD)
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
        // A separator is read alone, as a search reads it: not what its entry says of its child (W42).
        let here = |at: &u16| branch.key(usize::from(*at)).expect(HELD).here;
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
        let here = branch.key(nth).expect(HELD).here;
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
