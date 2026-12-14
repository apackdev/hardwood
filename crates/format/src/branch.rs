//! A branch: separators in order, and for each the page it leads to and what is known of everything under it.
//!
//! | bytes | holds |
//! | --- | --- |
//! | 0..16 | the page's header, its kind a branch and its entries the number of entries |
//! | 16..18 | how long the prefix is |
//! | 18 | how many bytes of summary each entry carries |
//! | 19 | zero |
//! | 20..20+p | the prefix: the bytes every separator of the branch begins with, stored once |
//! | then | a slot for each entry, in the order of their separators: where the entry begins |
//! | ... | nothing |
//! | to the end | the entries, each wherever it was put |
//!
//! An entry is a separator, after the prefix, and the child it leads to:
//!
//! | bytes | holds |
//! | --- | --- |
//! | 0 | bit 0: the separator goes on elsewhere. The rest zero |
//! | 1..3 | how many bytes of the separator are here |
//! | then | those bytes, and a [`Spill`] for the rest if it goes on |
//! | 6 bytes | the child's page |
//! | 4 | the child's checksum |
//! | 8 | the child's stamp |
//! | 8 | the interval stamp: the commit that last changed which keys this entry covers |
//! | 8 | how many keys are under the child |
//! | 16 | the content hash of everything under the child |
//! | then | the summary of everything under the child, of the width the page says |
//!
//! An entry covers the keys from its separator up to the next entry's. **The first separator is a fence**: it is
//! the separator the branch's parent holds for the branch, and down the leftmost spine of a tree it is empty. A
//! search never compares it. It is there so that a branch has one way to be written, with nothing stale in a
//! field nobody reads, and so that a walk can hold each branch to its parent: a page put where another should be
//! fails that though its own checksum is right. A separator is a key as a leaf's cell has one, with the same
//! limit and the same one way to be written.
//!
//! **Why every entry carries a count and a content hash.** They are not for reads. A range delete cuts whole
//! subtrees without visiting them, and has to say how many keys went and take what they hashed to out of the
//! tree's total; a drop needs the same. It has those from the entries of what it cut.
//!
//! What a summary's bytes mean is the tree's layout, in its catalog entry. Here they are bytes of one width for
//! the whole page, so that a page can be read with nothing but itself.
//!
//! It is read the three ways a leaf is: [`Branch::open`], [`Branch::entry`], and [`Branch::whole`] with the
//! checksum.

use crate::hash::Hash128;
use crate::leaf::{Limits, Part, Spill};
use crate::page::{self, Kind};
use crate::seq::Seq;
use crate::{Malformed, PageNumber, u16_at, u32_at, u64_at};

/// Where a branch's prefix begins.
const PREFIX: usize = page::Header::BYTES + 4;

/// How many bytes an entry is before its separator.
const ENTRY: usize = 3;

const KEY_SPILLS: u8 = 1 << 0;

/// What a branch knows of a child and of everything under it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Child {
    /// The page the child is.
    pub page: PageNumber,
    /// The checksum that page carries. A page left at its earlier content is whole and does not have this one.
    pub checksum: u32,
    /// The stamp that page carries: the newest commit that wrote anything under it.
    pub stamp: Seq,
    /// The commit that last changed which keys this entry covers.
    pub interval: Seq,
    /// How many keys are under it.
    pub count: u64,
    /// The content hash of everything under it.
    pub hash: Hash128,
}

impl Child {
    /// How many bytes one is stored in.
    pub const BYTES: usize = PageNumber::BYTES + 4 + 8 + 8 + 8 + 16;

    pub(crate) fn write(&self, into: &mut [u8]) {
        into[..6].copy_from_slice(&self.page.to_bytes());
        into[6..10].copy_from_slice(&self.checksum.to_le_bytes());
        into[10..18].copy_from_slice(&self.stamp.to_bytes());
        into[18..26].copy_from_slice(&self.interval.to_bytes());
        into[26..34].copy_from_slice(&self.count.to_le_bytes());
        into[34..50].copy_from_slice(&self.hash);
    }

    pub(crate) fn read(from: &[u8; Child::BYTES]) -> Child {
        let (mut page, mut hash) = ([0; PageNumber::BYTES], [0; 16]);
        page.copy_from_slice(&from[..6]);
        hash.copy_from_slice(&from[34..]);
        Child {
            page: PageNumber::from_bytes(page),
            checksum: u32_at(from, 6),
            stamp: Seq::from_bytes(u64_at(from, 10).to_le_bytes()),
            interval: Seq::from_bytes(u64_at(from, 18).to_le_bytes()),
            count: u64_at(from, 26),
            hash,
        }
    }
}

/// One entry of a branch.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry<'p> {
    /// The separator, after the branch's prefix.
    pub key: Part<'p>,
    /// The child it leads to.
    pub child: Child,
    /// The summary of everything under the child.
    pub summary: &'p [u8],
}

impl Entry<'_> {
    /// How many bytes of a page it takes, its slot included.
    #[must_use]
    pub fn bytes(&self) -> usize {
        2 + ENTRY + self.key.bytes() + Child::BYTES + self.summary.len()
    }
}

/// Why an entry was not put into a branch, or a branch not begun.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    /// The page has no room for it.
    Full,
    /// Its separator is not one an entry may hold, its summary is not of the page's width, or its child is the
    /// file's first page.
    NotAnEntry,
    /// The prefix is longer than a prefix may be.
    PrefixTooLong,
}

/// A branch being written into a page.
pub struct Writer<'p> {
    page: &'p mut [u8],
    stamp: Seq,
    prefix: usize,
    summary: usize,
    entries: usize,
    /// Where the lowest entry begins.
    low: usize,
}

impl<'p> Writer<'p> {
    /// Begin a branch in `page`, every separator of which begins with `prefix` and every entry of which carries
    /// `summary` bytes of summary.
    ///
    /// # Errors
    ///
    /// [`Refused::PrefixTooLong`] if the prefix is more than [`Limits`] allows, and [`Refused::Full`] if the page
    /// cannot hold the prefix and one slot, or is longer than a page can be.
    pub fn new(page: &'p mut [u8], stamp: Seq, prefix: &[u8], summary: u8) -> Result<Writer<'p>, Refused> {
        let len = page.len();
        if prefix.len() > Limits::of(len).prefix {
            return Err(Refused::PrefixTooLong);
        }
        if len > 1 << 16 || PREFIX + prefix.len() + 2 > len {
            return Err(Refused::Full);
        }
        page.fill(0);
        page[16..18].copy_from_slice(&(prefix.len() as u16).to_le_bytes());
        page[18] = summary;
        page[PREFIX..PREFIX + prefix.len()].copy_from_slice(prefix);
        Ok(Writer { page, stamp, prefix: prefix.len(), summary: usize::from(summary), entries: 0, low: len })
    }

    /// How many bytes are left for entries and their slots.
    #[must_use]
    pub fn room(&self) -> usize {
        self.low - (PREFIX + self.prefix + 2 * self.entries)
    }

    /// Put `entry` after every entry put so far. Its separator is to be greater than theirs: that is the caller's
    /// to see to.
    ///
    /// # Errors
    ///
    /// [`Refused::NotAnEntry`] if it is not one a branch of this page may hold, and [`Refused::Full`] if there is
    /// no room. The branch is then as it was.
    pub fn push(&mut self, entry: &Entry<'_>) -> Result<(), Refused> {
        let is_one = Limits::of(self.page.len()).takes_key(&entry.key)
            && entry.summary.len() == self.summary
            && entry.child.page.get() > 0;
        if !is_one {
            return Err(Refused::NotAnEntry);
        }
        if entry.bytes() > self.room() || self.entries == usize::from(u16::MAX) {
            return Err(Refused::Full);
        }
        let begins = self.low - (entry.bytes() - 2);
        let mut at = begins;
        self.page[at] = if entry.key.rest.is_some() { KEY_SPILLS } else { 0 };
        self.page[at + 1..at + 3].copy_from_slice(&(entry.key.here.len() as u16).to_le_bytes());
        at += ENTRY;
        self.page[at..at + entry.key.here.len()].copy_from_slice(entry.key.here);
        at += entry.key.here.len();
        if let Some(rest) = &entry.key.rest {
            rest.write(&mut self.page[at..at + Spill::BYTES]);
            at += Spill::BYTES;
        }
        entry.child.write(&mut self.page[at..at + Child::BYTES]);
        at += Child::BYTES;
        self.page[at..at + self.summary].copy_from_slice(entry.summary);
        let slot = PREFIX + self.prefix + 2 * self.entries;
        self.page[slot..slot + 2].copy_from_slice(&(begins as u16).to_le_bytes());
        (self.low, self.entries) = (begins, self.entries + 1);
        Ok(())
    }

    /// Give the page its header and its checksum. It is then a branch, whole.
    pub fn finish(self) -> u32 {
        self.finish_by(crate::hash::crc32c)
    }

    /// [`Writer::finish`], with CRC32C taken by `sum`: a function that gives what [`crate::hash::crc32c`] gives,
    /// on every input.
    pub fn finish_by(self, sum: impl Fn(u32, &[u8]) -> u32) -> u32 {
        let header = page::Header { kind: Kind::Branch, entries: self.entries as u16, stamp: self.stamp };
        header.write(self.page).expect("a page that held a branch's prefix holds a header");
        page::seal_by(self.page, sum).expect("and so can be sealed")
    }
}

/// Write the branch in `page` again over the separators it has: what each entry says of its child, and its summary,
/// written over where they lie, in the order of the slots, and the page given `stamp` and its checksum, taken by
/// `sum` as [`Writer::finish_by`] takes it. The prefix, the separators and where each entry lies stand. So of a
/// page a [`Writer`] laid, what is left is the page a writer lays for the same separators over these children, byte
/// for byte, and no separator was read, cut or laid to make it.
///
/// # Errors
///
/// What [`Branch::open`] and [`Branch::entry`] refuse of the page. [`Malformed::OutOfPage`] if `under` gives fewer
/// than the branch has entries, or more. [`Malformed::Reserved`] for a summary that is not of the page's width, or
/// a child that is the file's first page. Refused, the page may have been written over in part, and is no page.
pub fn write_over<'u>(
    page: &mut [u8],
    stamp: Seq,
    under: impl IntoIterator<Item = (Child, &'u [u8])>,
    sum: impl Fn(u32, &[u8]) -> u32,
) -> Result<u32, Malformed> {
    let entries = usize::from(Branch::open(page)?.header.entries);
    let mut under = under.into_iter();
    for nth in 0..entries {
        let (child, summary) = under.next().ok_or(Malformed::OutOfPage)?;
        over_entry(page, nth, child, summary)?;
    }
    if under.next().is_some() {
        return Err(Malformed::OutOfPage);
    }
    restamped(page, stamp, sum)
}

/// [`write_over`], of the entries `under` names and no other: each by how many entries are before it, in the order
/// of the slots. What the page says of every other child stands. So of a page a [`Writer`] laid, what is left is
/// the page a writer lays for the same separators over the children it had, but for those named (W39).
///
/// # Errors
///
/// As [`write_over`]; and [`Malformed::OutOfPage`] for an entry the branch has not, or one named that is not after
/// the one named before it.
pub fn write_over_at<'u>(
    page: &mut [u8],
    stamp: Seq,
    under: impl IntoIterator<Item = (usize, Child, &'u [u8])>,
    sum: impl Fn(u32, &[u8]) -> u32,
) -> Result<u32, Malformed> {
    Branch::open(page)?;
    let mut next = 0;
    for (nth, child, summary) in under {
        if nth < next {
            return Err(Malformed::OutOfPage);
        }
        over_entry(page, nth, child, summary)?;
        next = nth + 1;
    }
    restamped(page, stamp, sum)
}

/// What entry `nth` of the branch in `page` says of its child, and its summary, written over where they lie.
fn over_entry(page: &mut [u8], nth: usize, child: Child, summary: &[u8]) -> Result<(), Malformed> {
    let branch = Branch::open(page)?;
    let (prefix, wide) = (branch.prefix, branch.summary);
    // Where the entry says its child, past its separator, held to the page as a read holds it.
    let here = branch.entry(nth)?.key;
    let begins = usize::from(u16_at(page, PREFIX + prefix + 2 * nth));
    let at = begins + ENTRY + here.here.len() + if here.rest.is_some() { Spill::BYTES } else { 0 };
    if summary.len() != wide || child.page.get() == 0 {
        return Err(Malformed::Reserved);
    }
    child.write(&mut page[at..at + Child::BYTES]);
    page[at + Child::BYTES..at + Child::BYTES + wide].copy_from_slice(summary);
    Ok(())
}

/// The branch in `page` given `stamp` and its checksum, taken by `sum`.
fn restamped(page: &mut [u8], stamp: Seq, sum: impl Fn(u32, &[u8]) -> u32) -> Result<u32, Malformed> {
    let header = page::Header::read(page)?;
    page::Header { stamp, ..header }.write(page)?;
    page::seal_by(page, sum)
}

/// A branch, read from a page.
#[derive(Clone, Copy, Debug)]
pub struct Branch<'p> {
    page: &'p [u8],
    header: page::Header,
    prefix: usize,
    summary: usize,
}

impl<'p> Branch<'p> {
    /// The branch `page` says it is: its header, its prefix and its slots, each held to the page. The page's
    /// checksum is not looked at, and no entry is until it is asked for.
    ///
    /// # Errors
    ///
    /// What [`page::Header::read`] refuses; [`Malformed::NotA`] for a page of another kind;
    /// [`Malformed::Reserved`] for a byte kept zero that is not; [`Malformed::OverLimit`] for a prefix longer
    /// than one may be; [`Malformed::OutOfPage`] for a prefix or slots that do not lie within the page.
    pub fn open(page: &'p [u8]) -> Result<Branch<'p>, Malformed> {
        let header = page::Header::read(page)?;
        if header.kind != Kind::Branch {
            return Err(Malformed::NotA(Kind::Branch));
        }
        if page.len() < PREFIX || page.len() > 1 << 16 {
            return Err(Malformed::OutOfPage);
        }
        if page[19] != 0 {
            return Err(Malformed::Reserved);
        }
        let prefix = usize::from(u16_at(page, 16));
        let branch = Branch { page, header, prefix, summary: usize::from(page[18]) };
        if prefix > Limits::of(page.len()).prefix {
            return Err(Malformed::OverLimit);
        }
        if branch.slots_end() > page.len() {
            return Err(Malformed::OutOfPage);
        }
        Ok(branch)
    }

    /// The branch `page` is, if all of it is to be believed: its checksum is its bytes', and every entry is one.
    /// This reads the whole page.
    ///
    /// # Errors
    ///
    /// What [`page::check`], [`Branch::open`] and [`Branch::entry`] refuse; and [`Malformed::Reserved`] for entries that
    /// are not laid as the writer lays them: the first against the end of the page, each of the rest against the
    /// one before, and zeros between the slots and the last. So no two overlap and none is said twice.
    pub fn whole(page: &'p [u8]) -> Result<Branch<'p>, Malformed> {
        page::check(page)?;
        let branch = Branch::open(page)?;
        // As the writer lays them: the first against the end of the page, each of the rest against the one
        // before it, and nothing but zeros between the slots and the last. So no two lie over each other, none
        // is said twice, and a page has one way to be written.
        let mut above = page.len();
        for nth in 0..branch.len() {
            let begins = usize::from(u16_at(page, PREFIX + branch.prefix + 2 * nth));
            if begins + branch.entry(nth)?.bytes() - 2 != above {
                return Err(Malformed::Reserved);
            }
            above = begins;
        }
        if page[branch.slots_end()..above].iter().any(|byte| *byte != 0) {
            return Err(Malformed::Reserved);
        }
        Ok(branch)
    }

    fn slots_end(&self) -> usize {
        PREFIX + self.prefix + 2 * usize::from(self.header.entries)
    }

    /// The page's header.
    #[must_use]
    pub fn header(&self) -> page::Header {
        self.header
    }

    /// How many entries it has.
    #[must_use]
    pub fn len(&self) -> usize {
        usize::from(self.header.entries)
    }

    /// Whether it has none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// What every separator of the branch begins with.
    #[must_use]
    pub fn prefix(&self) -> &'p [u8] {
        &self.page[PREFIX..PREFIX + self.prefix]
    }

    /// How many bytes of summary each entry carries.
    #[must_use]
    pub fn summary(&self) -> usize {
        self.summary
    }

    /// How many bytes of the page the branch takes, laid as a writer lays it ([`Branch::whole`]): its header, its
    /// prefix, its slots, and its entries, of which the last lies lowest.
    #[must_use]
    pub fn used(&self) -> usize {
        let lowest = match self.len() {
            0 => self.page.len(),
            entries => usize::from(u16_at(self.page, PREFIX + self.prefix + 2 * (entries - 1))),
        };
        self.slots_end() + self.page.len().saturating_sub(lowest)
    }

    /// Whether any of its separators goes on elsewhere, by what each entry's first byte says: no entry is held to
    /// the page for it, and one that does not lie in the page says nothing.
    #[must_use]
    pub fn any_goes_on(&self) -> bool {
        (0..self.len()).any(|nth| {
            let begins = usize::from(u16_at(self.page, PREFIX + self.prefix + 2 * nth));
            self.page.get(begins).is_some_and(|flags| flags & KEY_SPILLS != 0)
        })
    }

    /// Every entry, in the order of the slots, each held to the page as it is come to.
    pub fn entries(&self) -> impl Iterator<Item = Result<Entry<'p>, Malformed>> + '_ {
        (0..self.len()).map(|nth| self.entry(nth))
    }

    /// The entry with `nth` entries before it, held to the page.
    ///
    /// # Errors
    ///
    /// [`Malformed::OutOfPage`] if the branch has no such entry, or the entry does not lie within the page after
    /// the slots; [`Malformed::OverLimit`] if it holds more of a separator than an entry may;
    /// [`Malformed::Reserved`] if it says what no entry says: a flag there is not, a separator that goes on from
    /// an entry not full of it, a spill of no bytes or in the file's first page, a child that is the file's first
    /// page.
    #[allow(
        clippy::inline_always,
        reason = "a search reads one a probe: called, an entry goes through memory, a seventh of a get's time (R15)"
    )]
    #[inline(always)]
    pub fn entry(&self, nth: usize) -> Result<Entry<'p>, Malformed> {
        let page = self.page;
        let (key, mut at) = self.through_key(nth)?;
        let child = page.get(at..at + Child::BYTES).and_then(|child| child.first_chunk());
        let child = Child::read(child.ok_or(Malformed::OutOfPage)?);
        at += Child::BYTES;
        let summary = page.get(at..at + self.summary).ok_or(Malformed::OutOfPage)?;
        if !Limits::of(page.len()).takes_key(&key) || child.page.get() == 0 {
            return Err(Malformed::Reserved);
        }
        Ok(Entry { key, child, summary })
    }

    /// The separator of the entry with `nth` entries before it, as [`Branch::entry`] gives it, with nothing of the
    /// entry read past it: what a search looks at. What the entry says of its child, and its summary, are not held
    /// to the page.
    ///
    /// # Errors
    ///
    /// What [`Branch::entry`] refuses for the entry's place, for the three bytes it begins with and for its
    /// separator.
    #[allow(
        clippy::inline_always,
        reason = "a search reads one a probe: called, a separator goes through memory, as an entry did (R15)"
    )]
    #[inline(always)]
    pub fn key(&self, nth: usize) -> Result<Part<'p>, Malformed> {
        let (key, _) = self.through_key(nth)?;
        if Limits::of(self.page.len()).takes_key(&key) { Ok(key) } else { Err(Malformed::Reserved) }
    }

    /// An entry up to the end of its separator, which [`Branch::key`] and [`Branch::entry`] both read: the
    /// separator, and where in the page what follows it begins. The slot and the three bytes the entry begins with
    /// are held to the page and to what an entry may say; the separator is not yet held to what a key may be.
    #[allow(clippy::inline_always, reason = "it is all of `Branch::key`, and the first half of `Branch::entry`")]
    #[inline(always)]
    fn through_key(&self, nth: usize) -> Result<(Part<'p>, usize), Malformed> {
        let page = self.page;
        if nth >= self.len() {
            return Err(Malformed::OutOfPage);
        }
        let begins = usize::from(u16_at(page, PREFIX + self.prefix + 2 * nth));
        if begins < self.slots_end() {
            return Err(Malformed::OutOfPage);
        }
        let head = page.get(begins..begins + ENTRY).ok_or(Malformed::OutOfPage)?;
        let flags = head[0];
        if flags & !KEY_SPILLS != 0 {
            return Err(Malformed::Reserved);
        }
        let here = usize::from(u16_at(head, 1));
        if here > Limits::of(page.len()).key {
            return Err(Malformed::OverLimit);
        }
        let mut at = begins + ENTRY;
        let bytes = page.get(at..at + here).ok_or(Malformed::OutOfPage)?;
        at += here;
        let rest = if flags & KEY_SPILLS != 0 {
            let spill = page.get(at..at + Spill::BYTES).and_then(|spill| spill.first_chunk());
            at += Spill::BYTES;
            Some(Spill::read(spill.ok_or(Malformed::OutOfPage)?))
        } else {
            None
        };
        Ok((Part { here: bytes, rest }, at))
    }
}

#[cfg(test)]
mod tests {
    use super::{Branch, Child, Entry, Refused, Writer};
    use crate::leaf::{Limits, Part, Spill};
    use crate::page::{self, Kind};
    use crate::seq::Seq;
    use crate::{Malformed, PageNumber};

    const fn page(number: u64) -> PageNumber {
        PageNumber::new(number).expect("it is within 48 bits")
    }

    const LOWER: Child = Child {
        page: page(7),
        checksum: 0x1122_3344,
        stamp: Seq::new(1, 4),
        interval: Seq::new(1, 2),
        count: 300,
        hash: [0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xAB, 0xAC, 0xAD, 0xAE, 0xAF],
    };

    const UPPER: Child = Child {
        page: page(0x0A0B_0C0D_0E0F),
        checksum: 0x5566_7788,
        stamp: Seq::new(1, 5),
        interval: Seq::new(1, 5),
        count: 0x0102_0304_0506_0708,
        hash: [0xB0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF],
    };

    /// A page of 137 bytes, which no file has, so that all of it can be read here.
    const PAGE: usize = 137;

    /// A branch of two entries whose separators begin `k:`, each with two bytes of summary. The first has no more
    /// separator than that, and the second's is `k:m`.
    #[rustfmt::skip]
    const GOLDEN: [u8; PAGE] = [
        2, 0, 2, 0,                         // a branch of two entries
        0x00, 0x00, 0x00, 0x00,             // its checksum, filled in below
        5, 0, 0, 0, 1, 0, 0, 0,             // written by place 5 of epoch 1
        2, 0, 2, 0,                         // a prefix of two bytes, two bytes of summary an entry, a zero
        b'k', b':',
        82, 0, 26, 0,                       // the entries begin at 82 and at 26
        // at 26, the second entry: one byte of separator, all of it
        0, 1, 0, b'm',
        0x0F, 0x0E, 0x0D, 0x0C, 0x0B, 0x0A, // its child's page
        0x88, 0x77, 0x66, 0x55,             // that page's checksum
        5, 0, 0, 0, 1, 0, 0, 0,             // its stamp
        5, 0, 0, 0, 1, 0, 0, 0,             // the interval stamp
        0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, // how many keys are under it
        0xB0, 0xB1, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, // their content hash
        0xB8, 0xB9, 0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF,
        0xD3, 0xD4,                         // and their summary
        // at 82, the first entry: no separator past the prefix
        0, 0, 0,
        7, 0, 0, 0, 0, 0,
        0x44, 0x33, 0x22, 0x11,
        4, 0, 0, 0, 1, 0, 0, 0,
        2, 0, 0, 0, 1, 0, 0, 0,
        0x2C, 0x01, 0, 0, 0, 0, 0, 0,
        0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7,
        0xA8, 0xA9, 0xAA, 0xAB, 0xAC, 0xAD, 0xAE, 0xAF,
        0xD1, 0xD2,
    ];

    /// The checksum of that page.
    const SUM: u32 = 0x9F01_6E44;

    fn golden() -> [u8; PAGE] {
        let mut page = GOLDEN;
        page[4..8].copy_from_slice(&SUM.to_le_bytes());
        page
    }

    fn entries() -> [Entry<'static>; 2] {
        let first = Entry { key: Part::whole(b""), child: LOWER, summary: &[0xD1, 0xD2] };
        [first, Entry { key: Part::whole(b"m"), child: UPPER, summary: &[0xD3, 0xD4] }]
    }

    /// As a leaf: a branch is whole only as the writer lays it.
    #[test]
    fn a_branch_laid_as_no_writer_lays_one_is_not_whole() {
        let mut page = [0xEE; 4096];
        let mut writer = Writer::new(&mut page, Seq::new(1, 5), b"k:", 2).expect("it has room");
        for key in [&b""[..], b"m", b"t"] {
            writer.push(&Entry { key: Part::whole(key), child: LOWER, summary: &[0xD1, 0xD2] }).expect("it has room");
        }
        writer.finish();
        assert!(Branch::whole(&page).is_ok());
        let slot = |nth: usize| super::PREFIX + 2 + 2 * nth;
        let laid = |change: &dyn Fn(&mut [u8; 4096])| {
            let mut page = page;
            change(&mut page);
            page::seal(&mut page).expect("it is a page");
            let entries = Branch::open(&page).expect("it opens").entries().filter(|entry| entry.is_ok()).count();
            (entries, Branch::whole(&page).err())
        };
        let twice = laid(&|page| page.copy_within(slot(1)..slot(1) + 2, slot(2)));
        assert_eq!(twice, (3, Some(Malformed::Reserved)));
        let swapped = laid(&|page| {
            let (first, second) = ([page[slot(1)], page[slot(1) + 1]], [page[slot(2)], page[slot(2) + 1]]);
            page[slot(1)..slot(1) + 2].copy_from_slice(&second);
            page[slot(2)..slot(2) + 2].copy_from_slice(&first);
        });
        assert_eq!(swapped, (3, Some(Malformed::Reserved)));
        assert_eq!(laid(&|page| page[2000] = 1), (3, Some(Malformed::Reserved)));
        assert_eq!(laid(&|_| {}), (3, None));
    }

    #[test]
    fn the_bytes_of_a_branch() {
        let mut page = [0xEE; PAGE];
        let mut writer = Writer::new(&mut page, Seq::new(1, 5), b"k:", 2).expect("it has room");
        assert_eq!(writer.room(), PAGE - 22);
        for entry in entries() {
            writer.push(&entry).expect("it has room");
        }
        assert_eq!(writer.room(), 0);
        assert_eq!(writer.finish(), SUM);
        assert_eq!(page, golden());
        for branch in [Branch::open(&page), Branch::whole(&page)] {
            let branch = branch.expect("it is a branch");
            assert_eq!(branch.header(), page::Header { kind: Kind::Branch, entries: 2, stamp: Seq::new(1, 5) });
            assert_eq!((branch.len(), branch.is_empty(), branch.prefix(), branch.summary()), (2, false, &b"k:"[..], 2));
            assert!(branch.entries().eq(entries().map(Ok)));
            assert_eq!(branch.entry(2), Err(Malformed::OutOfPage));
            // A separator read alone is the entry's.
            assert!((0..2).map(|nth| branch.key(nth)).eq(entries().map(|entry| Ok(entry.key))));
            assert_eq!(branch.key(2), Err(Malformed::OutOfPage));
        }
    }

    const ELSEWHERE: Spill = Spill { len: 9, page: page(3), hash: [7; 16], head: false };

    /// A branch written over is the branch a writer lays for the same separators over the children given: with a
    /// prefix, a summary, a separator that goes on elsewhere and one of no bytes. And it is refused, for children
    /// fewer or more than its entries, a summary of another width, and a child that is the file's first page.
    #[test]
    fn a_branch_written_over_is_the_one_a_writer_lays_over_those_children() {
        type Under<'u> = [(Child, &'u [u8]); 4];
        let long = [b'g'; 4096 / 8];
        let goes_on = Part { here: &long[..Limits::of(4096).key], rest: Some(ELSEWHERE) };
        let keys = [Part::whole(b""), goes_on, Part::whole(b"m"), Part::whole(b"t")];
        let laid = |stamp: Seq, under: &Under<'_>| {
            let mut page = [0xEE; 4096];
            let mut writer = Writer::new(&mut page, stamp, b"k:", 2).expect("it has room");
            for (key, (child, summary)) in keys.iter().zip(under) {
                writer.push(&Entry { key: *key, child: *child, summary }).expect("it has room");
            }
            let sum = writer.finish();
            (page, sum)
        };
        let was: Under<'_> = [(LOWER, &[1, 2]), (UPPER, &[3, 4]), (LOWER, &[5, 6]), (UPPER, &[7, 8])];
        let other = Child { page: page(99), checksum: 9, stamp: Seq::new(2, 7), interval: Seq::new(2, 6), ..LOWER };
        let last = Child { count: 1, hash: [3; 16], ..UPPER };
        let now: Under<'_> = [(UPPER, &[9, 9]), (other, &[3, 4]), (LOWER, &[5, 6]), (last, &[0, 1])];
        let (before, _) = laid(Seq::new(1, 5), &was);
        let (wanted, sum) = laid(Seq::new(2, 7), &now);
        let over = |under: &[(Child, &[u8])]| {
            let mut page = before;
            let sum = super::write_over(&mut page, Seq::new(2, 7), under.iter().copied(), crate::hash::crc32c);
            (page, sum)
        };
        let (written, said) = over(&now);
        assert_eq!(said, Ok(sum));
        assert!(written == wanted, "the page written over is the page laid");
        assert!(Branch::whole(&written).is_ok());
        // Written over with what it had, under the stamp it had, it is the page it was.
        let mut again = before;
        assert!(super::write_over(&mut again, Seq::new(1, 5), was, crate::hash::crc32c).is_ok());
        assert!(again == before, "what it had written over it changes nothing");
        // Refused.
        assert_eq!(over(&now[..3]).1, Err(Malformed::OutOfPage));
        let more = [now[0], now[1], now[2], now[3], now[0]];
        assert_eq!(over(&more).1, Err(Malformed::OutOfPage));
        let mut wide = now;
        wide[2].1 = &[5, 6, 7];
        assert_eq!(over(&wide).1, Err(Malformed::Reserved));
        let mut first = now;
        first[3].0.page = page_zero();
        assert_eq!(over(&first).1, Err(Malformed::Reserved));
        // A leaf is not written over as a branch.
        let mut leaf = [0; 4096];
        page::Header { kind: Kind::Leaf, entries: 0, stamp: Seq::new(1, 5) }.write(&mut leaf).expect("it is a page");
        let none = core::iter::empty::<(Child, &[u8])>();
        let refused = super::write_over(&mut leaf, Seq::new(1, 5), none, crate::hash::crc32c);
        assert_eq!(refused, Err(Malformed::NotA(Kind::Branch)));
    }

    /// A branch written over at some of its entries is the branch a writer lays for the same separators over the
    /// children it had, but for those: at none, at one, at the first and the last, at all. And it is refused for an
    /// entry it has not, for one named again or before the one named before it, and as a branch written over whole
    /// is. What it takes of its page and whether a separator goes on elsewhere are said.
    #[test]
    fn a_branch_written_over_at_some_entries_is_the_one_a_writer_lays_over_those_children() {
        type Under<'u> = [(Child, &'u [u8]); 4];
        let long = [b'g'; 4096 / 8];
        let goes_on = Part { here: &long[..Limits::of(4096).key], rest: Some(ELSEWHERE) };
        let laid = |keys: &[Part<'_>; 4], stamp: Seq, under: &Under<'_>| {
            let mut page = [0xEE; 4096];
            let mut writer = Writer::new(&mut page, stamp, b"k:", 2).expect("it has room");
            for (key, (child, summary)) in keys.iter().zip(under) {
                writer.push(&Entry { key: *key, child: *child, summary }).expect("it has room");
            }
            writer.finish();
            page
        };
        let was: Under<'_> = [(LOWER, &[1, 2]), (UPPER, &[3, 4]), (LOWER, &[5, 6]), (UPPER, &[7, 8])];
        let other = Child { page: page(99), checksum: 9, stamp: Seq::new(2, 7), interval: Seq::new(2, 6), ..LOWER };
        let now: Under<'_> = [(UPPER, &[9, 9]), (other, &[3, 5]), (other, &[5, 7]), (LOWER, &[0, 1])];
        for keys in [
            [Part::whole(b""), goes_on, Part::whole(b"m"), Part::whole(b"t")],
            [Part::whole(b""), Part::whole(b"c"), Part::whole(b"m"), Part::whole(b"t")],
        ] {
            let before = laid(&keys, Seq::new(1, 5), &was);
            let branch = Branch::open(&before).expect("it is a branch");
            assert_eq!(branch.any_goes_on(), keys[1].rest.is_some());
            let entries: usize = branch.entries().map(|entry| entry.expect("it is one").bytes()).sum();
            assert_eq!(branch.used(), 20 + 2 + entries, "its header, its prefix, and each entry with its slot");
            for named in [&[][..], &[2], &[0, 3], &[1, 2], &[0, 1, 2, 3]] {
                let mut wanted = was;
                named.iter().for_each(|nth| wanted[*nth] = now[*nth]);
                let wanted = laid(&keys, Seq::new(2, 7), &wanted);
                let mut page = before;
                let under = named.iter().map(|nth| (*nth, now[*nth].0, now[*nth].1));
                let sum = super::write_over_at(&mut page, Seq::new(2, 7), under, crate::hash::crc32c);
                assert_eq!(sum, page::checksum(&wanted), "{named:?}");
                assert!(page == wanted, "the page written over at {named:?} is the page laid");
                assert!(Branch::whole(&page).is_ok());
            }
            let over = |under: &[(usize, Child, &[u8])]| {
                let mut page = before;
                super::write_over_at(&mut page, Seq::new(2, 7), under.iter().copied(), crate::hash::crc32c)
            };
            assert_eq!(over(&[(4, LOWER, &[0, 0])]), Err(Malformed::OutOfPage));
            assert_eq!(over(&[(2, LOWER, &[0, 0]), (2, LOWER, &[0, 0])]), Err(Malformed::OutOfPage));
            assert_eq!(over(&[(2, LOWER, &[0, 0]), (1, LOWER, &[0, 0])]), Err(Malformed::OutOfPage));
            assert_eq!(over(&[(1, LOWER, &[0, 0]), (2, LOWER, &[0, 0, 0])]), Err(Malformed::Reserved));
            let first = Child { page: page_zero(), ..LOWER };
            assert_eq!(over(&[(3, first, &[0, 0])]), Err(Malformed::Reserved));
        }
        // A branch of no entries takes its header and its prefix, and a leaf is not written over as a branch.
        let mut none = [0; 4096];
        Writer::new(&mut none, Seq::new(1, 5), b"k:", 2).expect("it has room").finish();
        let branch = Branch::open(&none).expect("it is a branch");
        assert_eq!((branch.used(), branch.any_goes_on()), (22, false));
        let mut leaf = [0; 4096];
        page::Header { kind: Kind::Leaf, entries: 0, stamp: Seq::new(1, 5) }.write(&mut leaf).expect("it is a page");
        let nothing = core::iter::empty::<(usize, Child, &[u8])>();
        let refused = super::write_over_at(&mut leaf, Seq::new(1, 5), nothing, crate::hash::crc32c);
        assert_eq!(refused, Err(Malformed::NotA(Kind::Branch)));
    }

    /// A prefix and two entries of the most an entry may be, each with a separator that goes on elsewhere and the
    /// widest summary, at every size a page is: what is written is what is read.
    #[test]
    fn a_prefix_and_two_entries_of_the_most_there_can_be_fit_a_page() {
        let long = [7u8; 1 << 13];
        let mut room = [0u8; 1 << 16];
        for size in [4096, 8192, 16384, 32768, 65536] {
            let page = &mut room[..size];
            let limits = Limits::of(size);
            let mut writer = Writer::new(page, Seq::NONE, &long[..limits.prefix], 255).expect("it has room");
            let key = Part { here: &long[..limits.key], rest: Some(ELSEWHERE) };
            let most = Entry { key, child: UPPER, summary: &long[..255] };
            for _ in 0..2 {
                writer.push(&most).expect("two fit");
            }
            writer.finish();
            let branch = Branch::whole(page).expect("it is a branch");
            assert!(branch.entries().eq([Ok(most), Ok(most)]), "{size}");
        }
    }

    #[test]
    fn what_is_no_entry_is_refused_and_so_is_one_there_is_no_room_for() {
        let mut page = [0; PAGE];
        let long = [7u8; 18];
        assert_eq!(Writer::new(&mut page, Seq::NONE, &long, 0).err(), Some(Refused::PrefixTooLong));
        assert_eq!(Writer::new(&mut [0; 21], Seq::NONE, b"", 0).err(), Some(Refused::Full));
        let mut writer = Writer::new(&mut page, Seq::NONE, b"", 2).expect("it has room");
        let summary: &[u8] = &[1, 2];
        let rest = Some(ELSEWHERE);
        let header = Child { page: page_zero(), ..LOWER };
        let no_entries = [
            ("more of a separator than an entry may hold", Entry { key: Part::whole(&long), child: LOWER, summary }),
            (
                "a separator that goes on from an entry not full of it",
                Entry { key: Part { here: b"k", rest }, child: LOWER, summary },
            ),
            ("a summary of another width", Entry { key: Part::whole(b"k"), child: LOWER, summary: &[1] }),
            ("a child that is the file's first page", Entry { key: Part::whole(b"k"), child: header, summary }),
        ];
        for (what, no_entry) in no_entries {
            assert_eq!(writer.push(&no_entry), Err(Refused::NotAnEntry), "{what}");
        }
        let one = Entry { key: Part::whole(b"k"), child: LOWER, summary };
        let room = writer.room();
        writer.push(&one).expect("it has room");
        writer.push(&one).expect("it has room");
        assert_eq!(writer.push(&one), Err(Refused::Full));
        assert_eq!(writer.room(), room - 2 * one.bytes());
        writer.finish();
        assert_eq!(Branch::whole(&page).expect("it is a branch").len(), 2);
    }

    fn page_zero() -> PageNumber {
        page(0)
    }

    /// With its checksum made right again, so that what is wrong with it is what it is refused for.
    fn sealed(mut page: [u8; PAGE]) -> [u8; PAGE] {
        page::seal(&mut page).expect("it is long enough");
        page
    }

    #[test]
    fn what_is_not_a_branch_is_refused_for_what_it_is() {
        let with = |at: usize, byte: u8| {
            let mut page = golden();
            page[at] = byte;
            sealed(page)
        };
        assert_eq!(Branch::open(&with(0, 1)).err(), Some(Malformed::NotA(Kind::Branch)));
        assert_eq!(Branch::open(&with(16, 18)).err(), Some(Malformed::OverLimit));
        assert_eq!(Branch::open(&with(19, 1)).err(), Some(Malformed::Reserved));
        assert_eq!(Branch::open(&with(2, 80)).err(), Some(Malformed::OutOfPage));
        let refused = [
            ("a slot that points into the slots", 22, 25, 0, Malformed::OutOfPage),
            ("a slot that points past the page", 22, PAGE as u8, 0, Malformed::OutOfPage),
            ("an entry that runs off the end", 83, 9, 0, Malformed::OutOfPage),
            ("a summary wider than what is left", 18, 3, 0, Malformed::OutOfPage),
            ("more of a separator than an entry may hold", 27, 18, 1, Malformed::OverLimit),
            ("a flag there is not", 82, 2, 0, Malformed::Reserved),
            ("a separator that goes on from an entry not full of it", 26, 1, 1, Malformed::Reserved),
            ("a child that is the file's first page", 85, 0, 0, Malformed::Reserved),
        ];
        for (what, at, byte, nth, why) in refused {
            let page = with(at, byte);
            let branch = Branch::open(&page).expect("its header, prefix and slots are a branch's");
            assert_eq!(branch.entry(nth).err(), Some(why), "{what}");
            assert_eq!(Branch::whole(&page).err(), Some(why), "{what}");
            // A separator read alone is refused for what is wrong up to its end, and not for what is wrong past it:
            // what the entry says of its child, and its summary.
            let past_it = [
                "an entry that runs off the end",
                "a summary wider than what is left",
                "a child that is the file's first page",
            ];
            let alone = branch.key(nth).err();
            assert_eq!(alone, (!past_it.contains(&what)).then_some(why), "{what}, its separator alone");
        }
        // Only the whole pass looks at the checksum.
        let mut torn = golden();
        torn[PAGE - 1] ^= 1;
        assert_eq!(Branch::open(&torn).map(|branch| branch.len()), Ok(2));
        assert!(matches!(Branch::whole(&torn), Err(Malformed::Checksum { .. })));
        assert_eq!(Branch::open(&golden()[..15]).err(), Some(Malformed::TooShort { needs: 16, has: 15 }));
    }

    /// Every byte of the branch made every value it can be: whatever the page then says, opening it and asking
    /// for each entry gives entries that lie within the page and are ones a writer would write, or reasons, and
    /// never looks outside the page.
    #[test]
    fn no_byte_of_a_branch_makes_reading_it_look_outside_the_page() {
        let (mut entries, mut refused) = (0, 0);
        for at in 0..PAGE {
            for byte in 0..=255u8 {
                let mut page = golden();
                page[at] = byte;
                let Ok(branch) = Branch::open(&page) else {
                    refused += 1;
                    continue;
                };
                for (nth, entry) in branch.entries().enumerate() {
                    // Its separator read alone is the entry's, wherever there is an entry.
                    let alone = branch.key(nth);
                    match entry {
                        Ok(entry) => {
                            assert_eq!(alone, Ok(entry.key), "byte {at} made {byte}, entry {nth}");
                            entries += 1;
                            let is_one = Limits::of(PAGE).takes_key(&entry.key) && entry.child.page.get() > 0;
                            assert!(is_one && entry.summary.len() == branch.summary());
                        }
                        Err(_) => refused += 1,
                    }
                }
            }
        }
        assert!(entries > 10_000 && refused > 1000, "{entries} entries and {refused} refused");
    }
}
