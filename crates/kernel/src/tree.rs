//! The tree: keys in order under named trees, read at a commit or in the write that is open.
//!
//! A database is a catalog of named trees, and the catalog is a tree like any other whose values are what
//! `format::catalog` says of each. A commit is a catalog's root. Nothing a commit wrote is written over, so a
//! commit is read for as long as it is kept, by going down from its root.
//!
//! **What a write changes is in memory until it commits.** A node is a page in the file, or it is rows or
//! entries in memory. Changing a page's node reads the page into memory and changes that; nothing in the file
//! changes. At commit the changed nodes are written, the lowest first: rows are packed into as many leaves as
//! they need, each leaf is given a page and sealed, and its parent is then written with the leaf's page, its
//! checksum and its stamp, and so on up to a new catalog. So a tree takes its shape when it is written, and a
//! page is given its place when its commit is made.
//!
//! **A commit the system refuses has changed nothing.** The nodes are written from, not taken apart, so the
//! write is as it was and may be committed again. What reached the file is pages nothing refers to.
//!
//! **What every branch entry says of its child** it is given when the child is written: how many keys are under
//! it, and their content hash, which is the sum of [`lift`] over them.
//!
//! **Every way down is held to the tree's height.** The catalog says how many levels a tree has. A page so many
//! levels below the root is a branch and the last is a leaf, and a page of the other kind is an error on that
//! read. So every leaf of a tree is as far down as every other, and a tree is written so: a branch left with one
//! child is still a branch, unless it is the root, which then gives way to its child.
//!
//! What is here so far: trees made with a layout or by what is put into them, dropped, renamed and swapped; put,
//! insert if absent, compare and put, delete, and delete of a range, which cuts out whole pages it does not
//! read; get, scan, count and the names of the trees. A read is of the open write, of the newest commit, or of a
//! commit that is held, and of no other: a commit nothing holds has pages that are written over.
//!
//! **What a commit stops using is found when it is made.** A node in memory remembers the page it was read
//! from. A page the write still has as a page is used, with all under it; a page it read into memory is written
//! again somewhere else, so it and what it spilled wait in [`crate::space`]'s queue; and a page it neither has
//! nor read went whole, with everything under it, and is read a few pages a commit by the commits after. Nothing
//! is noted as the write goes, so a write given up or gone back to a mark has nothing to undo.
//!
//! **A commit's pages are counted, then placed, then written.** The smallest free extent that holds them all is
//! found by their count, so a commit is packed once to count and once to write. Where no extent holds them, each
//! key or value that spills into several pages is kept a run of its own, from the smallest extent that holds it,
//! and the pages that go one at a time then fill the largest extents left, largest first.
//! A commit that fails gives back every run it took.
//!
//! **How full a page is.** What needs more than one page is cut so that its last two are as full as each other,
//! and what a write leaves under half a page is joined, when the commit is made, to the node before it under
//! the same branch, unless the two, cut as the write cuts them, would be cut back where they meet. The end of a tree is filled and left alone, so rows put in order fill their pages.
//!
//! **A mark is the write's trees as they were.** A node in memory is shared, and copied only where it is
//! changed, so a mark shares every node with the write until the write changes it: setting one costs a count for
//! each tree touched, and what it then holds is what is changed after it. Going back to a mark is having those
//! trees again.
//!
//! **What a tree sums is kept in every entry over it.** A tree made with a layout keeps the sum of one field and
//! the least and greatest of another, of everything under each page, in the page's entry in its parent, and of
//! the whole tree in the catalog. So a sum, a least and a greatest over a range are had from the entries of the
//! pages that lie wholly in it, as a count is, and a key is found by how many come before it the same way.

use alloc::collections::{BTreeMap, BTreeSet, BinaryHeap};
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::ops::{Bound, RangeBounds};

use hardwood_format::branch::{self, Branch, Child};
use hardwood_format::catalog;
pub use hardwood_format::catalog::{Field, Layout};
use hardwood_format::file::Database;
use hardwood_format::hash::{Blake3, CHUNK, Hash128};
use hardwood_format::head::{self, Head, Run};
use hardwood_format::journal::{Extents, Op, Record};
use hardwood_format::leaf::{self, Cell, Leaf, Limits, Part, Spill};
use hardwood_format::page::{self, Kind};
use hardwood_format::seq::Seq;
use hardwood_format::{Malformed, PageNumber};

use crate::space::{Extent, Space};

mod build;
mod cells;
mod chain;
mod changed;
mod cuts;
mod laid;
mod load;
mod over;
mod read;
mod verify;
mod write;

use crate::store::{self, Access, Kept, Store};
use crate::system::File;
use crate::tracked::Ranges;
use cuts::{branch_cuts, leaf_cuts};
use laid::{Buffer, Laid};
pub use load::{LOAD_EXTENT, Load};
use over::Over;

/// Bytes: a key, a value or a tree's name.
pub type Bytes = Vec<u8>;

/// Bytes held once and shared (W13): a put's value is copied once, and the row the write holds, the row held beside a
/// leaf and what the write says it did each count it and do not copy it. No bytes are held as nothing, and asked for
/// nothing: a row with no value is most of an index.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shared(Option<Rc<[u8]>>);

impl Shared {
    /// How many bytes the allocator was asked for, to the byte: nothing for no bytes, and else the two counts a
    /// shared buffer begins with and its bytes, to the next whole word.
    #[must_use]
    pub fn asked(&self) -> usize {
        match &self.0 {
            None => 0,
            Some(bytes) => (2 * size_of::<usize>() + bytes.len()).next_multiple_of(align_of::<usize>()),
        }
    }
}

/// Looked for by its bytes: it is ordered and equal as they are, no bytes being held one way only.
impl core::borrow::Borrow<[u8]> for Shared {
    fn borrow(&self) -> &[u8] {
        self
    }
}

impl core::ops::Deref for Shared {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.0.as_deref().unwrap_or(&[])
    }
}

impl From<&[u8]> for Shared {
    fn from(bytes: &[u8]) -> Shared {
        Shared((!bytes.is_empty()).then(|| bytes.into()))
    }
}

impl From<Vec<u8>> for Shared {
    fn from(bytes: Vec<u8>) -> Shared {
        Shared::from(&bytes[..])
    }
}

impl FromIterator<u8> for Shared {
    /// One buffer, asked for once where the iterator knows its length.
    fn from_iter<I: IntoIterator<Item = u8>>(bytes: I) -> Shared {
        let bytes: Rc<[u8]> = bytes.into_iter().collect();
        Shared((!bytes.is_empty()).then_some(bytes))
    }
}

/// The key a page written begins at, as its parent will say it: borrowed from the node it was built from where
/// that has it, so that a child not changed asks the allocator for nothing (W20).
type Fence<'n> = alloc::borrow::Cow<'n, [u8]>;

/// What the children read under a branch held as its page came to, written (W39): each page under the key it begins
/// at, and where each child's pages end among them, if any child came to no page or to more than one.
type Came<'n> = (Vec<(Fence<'n>, Under)>, Option<Vec<usize>>);

/// The separator of an entry of a branch held in memory: the key its child begins at, whole. One read from a page
/// lies in a buffer it shares with every other separator of that page, so that a branch read asks the allocator
/// for one buffer and not for a key a child (W24); one a write makes is its own bytes.
#[derive(Clone)]
pub(crate) enum Sep {
    /// The bytes `from..to` of the buffer a branch's separators were read into.
    Read(Rc<Vec<u8>>, u32, u32),
    /// Its own bytes.
    Own(Bytes),
}

impl core::ops::Deref for Sep {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Sep::Read(buffer, from, to) => &buffer[*from as usize..*to as usize],
            Sep::Own(bytes) => bytes,
        }
    }
}

impl Sep {
    /// Its bytes.
    pub(crate) fn as_slice(&self) -> &[u8] {
        self
    }
}

impl From<Bytes> for Sep {
    fn from(bytes: Bytes) -> Sep {
        Sep::Own(bytes)
    }
}

impl From<&[u8]> for Sep {
    fn from(bytes: &[u8]) -> Sep {
        Sep::Own(bytes.to_vec())
    }
}

/// For the unit tests, which compare entries: the kernel compares bytes.
#[cfg(test)]
impl PartialEq for Sep {
    fn eq(&self, other: &Sep) -> bool {
        **self == **other
    }
}

impl core::fmt::Debug for Sep {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        (**self).fmt(f)
    }
}

/// A key of a page as [`Db::held`] holds it: what its cell holds, and all of it after the page's prefix where it lies
/// in part elsewhere, read once.
struct Held<'a> {
    here: &'a [u8],
    whole: Option<Bytes>,
}

impl Held<'_> {
    /// All of the key after the page's prefix.
    fn bytes(&self) -> &[u8] {
        self.whole.as_deref().unwrap_or(self.here)
    }
}

/// The keys from one bound to another.
pub type Range = (Bound<Bytes>, Bound<Bytes>);

/// What a read is of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum At {
    /// The write that is open, with everything it has done so far.
    Writing,
    /// What the newest commit left.
    Newest,
    /// What the commit a handle holds left.
    Held(u64),
}

/// Why something was not done.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    /// It needs a write to be open, and none is.
    NoWrite,
    /// The tree reads through a store readers share, which is never written: a reader's tree takes no write, and is
    /// moved to no other commit.
    Reading,
    /// A write is open, and one is open at a time.
    WriteOpen,
    /// The handle it names holds nothing: it was never given, or was let go.
    NoSuchHold,
    /// The tree keeps no such summary.
    NoSuchSummary,
    /// The tree it names is not there.
    NoSuchTree,
    /// The mark it names was never set, or has been taken away.
    NoSuchMark,
    /// A tree of the name it would give is there already.
    TreeThere,
    /// A field of the layout it would make a tree with is of a width that field may not be.
    FieldUnsound,
    /// The value is too short to hold a field the tree keeps a summary of.
    ValueLacksField,
    /// The tree would be more than 255 levels.
    TooDeep,
    /// A key put into a tree being built aside is not past the key put before it, or a key of those asked for
    /// together ([`Db::get_many_with`]) is before the one given before it.
    OutOfOrder,
    /// A tree being built aside is to write this many pages one after another, and what it is filling has fewer left:
    /// it is to be given more ([`Load::give`]) and asked again.
    NoRoom {
        /// How many.
        pages: u64,
    },
    /// The feed consumer's cursor is not where it was read: it was lost with what was derived beside it, or another
    /// of the same consumer moved it.
    CursorMoved,
    /// The commit is not one of the history the write builds on: a recovery lost it, or it is not made yet.
    NotInHistory {
        /// Which.
        seq: Seq,
    },
    /// The page store refused, or found a page that is not to be believed.
    Store(store::Error),
    /// A page is whole and is not what the tree has there: a leaf where a branch must be, an entry that is not
    /// one, or bytes in pages of their own that are not what their hash says.
    NotTheTree(Malformed),
}

impl From<store::Error> for Error {
    fn from(error: store::Error) -> Error {
        Error::Store(error)
    }
}

impl From<Malformed> for Error {
    fn from(why: Malformed) -> Error {
        Error::NotTheTree(why)
    }
}

/// The longest value that is lifted as it is: no longer than a cell of any page may have one, so that one that lies in
/// pages of its own is always lifted by its hash.
pub const LIFTED: usize = Limits::of(4096).value;

/// What the content hash is a sum of: the hash of a key's length, the key and the value, as a number. The
/// length is there so that a byte at the end of a key and the same byte at the start of its value are not one
/// row. A value longer than [`LIFTED`] is there by its hash, which whoever has where it lies has without reading it.
#[must_use]
pub fn lift(key: &[u8], value: &[u8]) -> u128 {
    if value.len() > LIFTED {
        return lift_hashed(key, &Blake3::of(value));
    }
    let mut hash = Blake3::new();
    hash.update(&(key.len() as u64).to_le_bytes());
    hash.update(key);
    hash.update(value);
    u128::from_le_bytes(hash.finish_128())
}

/// The same of a long value, whose hash this is. The length says that it is, so that no short value is the same row.
fn lift_hashed(key: &[u8], value: &Hash128) -> u128 {
    let mut hash = Blake3::new();
    hash.update(&(key.len() as u64 | 1 << 63).to_le_bytes());
    hash.update(key);
    hash.update(value);
    u128::from_le_bytes(hash.finish_128())
}

/// A row's value, in memory: its bytes, or, of one too long for a cell that the write has not changed, where it lies. It is
/// read there when it is asked for, and carried from leaf to leaf without being read or written. Of one the write has
/// appended to, what of it stays where it lies and what is new.
#[derive(Clone, Debug)]
enum Value {
    Here(Shared),
    /// Bytes in memory that are longer than [`LIFTED`], and what they hash to: hashed once, where they were brought
    /// into the write ([`Value::brought`]). Their row is lifted by it, and the commit that writes them in pages of
    /// their own says it of them; neither hashes them again (W34). Bytes are never changed where they are held, and
    /// what is made of them and more bytes is hashed anew.
    Hashed(Shared, Hash128),
    There(Spill),
    Grown(Rc<Grown>),
}

/// A value the write has appended to: the runs of it that stay where they lie, and its bytes after them, which the
/// commit writes as a run of their own, with a head that lists them all (`format::head`).
#[derive(Clone)]
struct Grown {
    /// Whole pages of the value as it was, in order. The first is never written again.
    kept: Vec<Run>,
    /// Its bytes after them: a copy of its last page if that was not full, and what was appended, and any runs that
    /// were merged into them.
    tail: Bytes,
    /// How many bytes it is.
    len: u64,
    /// Its hash as it stands, to be given what is appended next.
    hashing: Blake3,
    /// What it hashes to.
    hash: Hash128,
}

impl core::fmt::Debug for Grown {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Grown")
            .field("kept", &self.kept)
            .field("tail", &self.tail.len())
            .field("len", &self.len)
            .field("hash", &self.hash)
            .finish_non_exhaustive()
    }
}

impl Grown {
    /// Bytes that were nowhere but in memory, to be appended to.
    fn of(bytes: &[u8]) -> Grown {
        let mut hashing = Blake3::new();
        hashing.update(bytes);
        let hash = hashing.finish_128();
        Grown { kept: Vec::new(), tail: bytes.to_vec(), len: bytes.len() as u64, hashing, hash }
    }

    /// `bytes` after it.
    fn push(&mut self, bytes: &[u8]) {
        self.tail.extend_from_slice(bytes);
        self.hashing.update(bytes);
        self.len += bytes.len() as u64;
        self.hash = self.hashing.finish_128();
    }

    /// The runs it lies in once its tail lies at `tail`.
    fn runs(&self, tail: PageNumber, size: usize) -> Vec<Run> {
        let mut runs = self.kept.clone();
        runs.push(Run { page: tail, pages: (self.tail.len() as u64).div_ceil(size as u64) });
        runs
    }
}

/// A row in memory.
type Row = (Bytes, Value);

impl Value {
    /// Bytes brought into a write, to be a row's value: with what they hash to, taken here and once, if they are
    /// longer than [`LIFTED`].
    fn brought(bytes: Shared) -> Value {
        if bytes.len() > LIFTED {
            let hash = Blake3::of(&bytes);
            Value::Hashed(bytes, hash)
        } else {
            Value::Here(bytes)
        }
    }

    /// Its bytes, if they are in memory whole.
    fn here(&self) -> Option<&Shared> {
        match self {
            Value::Here(bytes) | Value::Hashed(bytes, _) => Some(bytes),
            Value::There(_) | Value::Grown(_) => None,
        }
    }

    /// How many bytes of a cell it takes.
    fn in_cell(&self, limits: Limits) -> usize {
        match self.here() {
            Some(bytes) if bytes.len() <= limits.value => bytes.len(),
            _ => Spill::BYTES,
        }
    }

    /// How many bytes it is.
    fn len(&self) -> u64 {
        match self {
            Value::Here(bytes) | Value::Hashed(bytes, _) => bytes.len() as u64,
            Value::There(spill) => spill.len,
            Value::Grown(grown) => grown.len,
        }
    }

    /// How many bytes of it are in memory.
    fn in_memory(&self) -> usize {
        match self {
            Value::Here(bytes) | Value::Hashed(bytes, _) => bytes.len(),
            Value::There(_) => Spill::BYTES,
            Value::Grown(grown) => Spill::BYTES + grown.tail.len() + grown.kept.len() * 12,
        }
    }

    /// What its row adds to the content hash.
    fn lift(&self, key: &[u8]) -> u128 {
        match self {
            Value::Here(bytes) => lift(key, bytes),
            Value::Hashed(_, hash) => lift_hashed(key, hash),
            Value::There(spill) => lift_hashed(key, &spill.hash),
            Value::Grown(grown) => lift_hashed(key, &grown.hash),
        }
    }
}

/// What a parent says of a page under it: the facts every entry has, and the summary of everything under the
/// page, as the bytes the entry has, whatever the tree's layout makes of them.
#[derive(Clone, Copy, Debug)]
struct Under {
    child: Child,
    summary: [u8; catalog::SUMMARY],
}

impl core::ops::Deref for Under {
    type Target = Child;

    fn deref(&self) -> &Child {
        &self.child
    }
}

impl Under {
    /// What the catalog says of a tree's root, if it has one.
    fn root(entry: &catalog::Entry<'_>) -> Option<Under> {
        entry.root.map(|(page, checksum, stamp)| {
            let (interval, count, hash) = (entry.swapped, entry.count, entry.hash);
            Under::new(Child { page, checksum, stamp, interval, count, hash }, entry.summary)
        })
    }

    fn new(child: Child, summary: &[u8]) -> Under {
        let mut kept = [0; catalog::SUMMARY];
        kept[..summary.len().min(catalog::SUMMARY)].copy_from_slice(&summary[..summary.len().min(catalog::SUMMARY)]);
        Under { child, summary: kept }
    }
}

/// The summary of some rows: the sum of the field a tree sums, and the least and the greatest of the field it
/// orders by. Of no rows it is nothing, the least above every number and the greatest below.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Summary {
    sum: u128,
    least: u128,
    greatest: u128,
}

impl Summary {
    const NONE: Summary = Summary { sum: 0, least: u128::MAX, greatest: 0 };

    /// A field of a value: an unsigned number, its first byte the most significant. A write holds each value it puts to
    /// the fields its tree keeps a summary of, so one without is a file's whose catalog says another layout than the
    /// tree was written under, or whose value is not the one put.
    fn field(field: Field, value: &[u8]) -> Result<u128, Malformed> {
        let at = usize::from(field.at);
        let bytes = value.get(at..at + usize::from(field.width)).ok_or(Malformed::Reserved)?;
        Ok(bytes.iter().fold(0, |number, byte| (number << 8) | u128::from(*byte)))
    }

    /// The summary of one row of a tree of this layout.
    fn of(layout: Layout, value: &[u8]) -> Result<Summary, Malformed> {
        let ordered = layout.least_and_greatest.map(|field| Summary::field(field, value)).transpose()?;
        Ok(Summary {
            sum: layout.sum.map_or(Ok(0), |field| Summary::field(field, value))?,
            least: ordered.unwrap_or(u128::MAX),
            greatest: ordered.unwrap_or(0),
        })
    }

    fn with(self, more: Summary) -> Summary {
        Summary {
            sum: self.sum.wrapping_add(more.sum),
            least: self.least.min(more.least),
            greatest: self.greatest.max(more.greatest),
        }
    }

    /// As an entry has it: sixteen bytes of sum if the tree keeps one, then the least and the greatest.
    fn bytes(self, layout: Layout) -> [u8; catalog::SUMMARY] {
        let mut bytes = [0; catalog::SUMMARY];
        let mut at = 0;
        if layout.sum.is_some() {
            bytes[..16].copy_from_slice(&self.sum.to_le_bytes());
            at = 16;
        }
        if layout.least_and_greatest.is_some() {
            bytes[at..at + 16].copy_from_slice(&self.least.to_le_bytes());
            bytes[at + 16..at + 32].copy_from_slice(&self.greatest.to_le_bytes());
        }
        bytes
    }

    /// As an entry had it.
    fn read(layout: Layout, bytes: &[u8; catalog::SUMMARY]) -> Summary {
        let number = |at: usize| {
            let mut sixteen = [0; 16];
            sixteen.copy_from_slice(&bytes[at..at + 16]);
            u128::from_le_bytes(sixteen)
        };
        let at = if layout.sum.is_some() { 16 } else { 0 };
        let ordered = layout.least_and_greatest.map(|_| (number(at), number(at + 16)));
        Summary {
            sum: if layout.sum.is_some() { number(0) } else { 0 },
            least: ordered.map_or(u128::MAX, |(least, _)| least),
            greatest: ordered.map_or(0, |(_, greatest)| greatest),
        }
    }
}

/// A node of a tree: a page in the file, or what a write has made of one.
#[derive(Clone, Debug)]
enum Node {
    /// A page, and what its parent says of it.
    Page(Under),
    /// Keys in order and what is under each, and what they were read from.
    Leaf(Rc<Vec<Row>>, Read),
    /// A leaf a write changes, as the bytes the writer lays for its cells, and what it was read from (W5).
    Laid(Laid, Read),
    /// Separators in order and the node each leads to, and what they were read from. The first is the branch's
    /// fence.
    Branch(Rc<Vec<(Sep, Node)>>, Read),
    /// A branch a write passes through, as the page it was read from and the children the write read under it
    /// (W39).
    Over(Rc<Over>, Read),
}

impl Node {
    /// A leaf held as bytes as the rows the path of rows holds; any other node as it is. Where a leaf's rows are
    /// changed as a whole, by a cut of a range, a join or a weighing of two side by side, it is held so from then on.
    ///
    /// And a branch held as its page as its entries in memory, where they are changed as a whole or gone over one by
    /// one: it has that page's entries, each in its place, and so has the page still (W38).
    fn by_rows(self) -> Node {
        match self {
            Node::Laid(laid, read) => Node::Leaf(Rc::new(laid.rows()), read),
            Node::Over(over, read) => {
                Node::Branch(Rc::new(over.entries()), Read { was: Some(Rc::clone(over.page())), ..read })
            }
            node => node,
        }
    }
}

/// What a node in memory was read from: its pages, none if it was made in memory and more than one if nodes were
/// joined, and the interval stamp its parent's entry had for it. A node made in memory, or come to cover keys another
/// covered without the pages under it saying so, has none, and its entry's interval is the commit's. So has one others
/// were joined to, which covers keys none of them covered alone; it keeps each one's in `parts`, for each page it is
/// written again as to take the newest of those whose keys it covers.
#[derive(Clone, Debug, Default)]
struct Read {
    pages: Vec<PageNumber>,
    interval: Option<Seq>,
    /// Of a node others were joined to, each in order: where it began, as its parent's separator had it, and its
    /// entry's interval, none if it came to cover keys another covered. The node's own interval is then none.
    parts: Vec<(Bytes, Option<Seq>)>,
    /// Of a branch: the page it was read from, while its entries are that page's, each in its place, and none of its
    /// separators goes on elsewhere. Written again with each entry leading to one page still, the branch is this
    /// page with what it says of its children written over (W38): [`Db::written_over`]. Whatever takes an entry
    /// from a branch in memory or gives it one lets go of the page: a range cut out of it, and a join, of the branch
    /// an entry is taken from and of the branch that is given another's entries.
    was: Option<Rc<[u8]>>,
}

/// Whether two runs of keys, each from its separator to where the next begins, none for the last, have a key in
/// common: each begins before the other ends.
fn meets((low, high): (&[u8], Option<&[u8]>), (from, to): (&[u8], Option<&[u8]>)) -> bool {
    let before = |begins: &[u8], ends: Option<&[u8]>| ends.is_none_or(|ends| begins < ends);
    before(low, to) && before(from, high)
}

impl Read {
    /// What a node read from this page, as its parent says it, was read from.
    fn of(child: &Child) -> Read {
        Read { pages: vec![child.page], interval: Some(child.interval), parts: Vec::new(), was: None }
    }
}

/// A tree as a write has it.
#[derive(Clone, Debug)]
struct Tree {
    /// Its root, if it has one, and how many levels it has as it stands: of a root in memory, the level the root
    /// is at, whatever it holds.
    root: Option<Node>,
    height: u8,
    created: Seq,
    /// The commit that last made its root a page that commit did not write.
    swapped: Seq,
    layout: Layout,
}

impl Tree {
    fn new(created: Seq, layout: Layout) -> Tree {
        Tree { root: None, height: 0, created, swapped: Seq::NONE, layout }
    }

    /// Whether a value of `len` bytes holds every field the tree keeps a summary of.
    fn takes(&self, len: u64) -> bool {
        takes(self.layout, len)
    }
}

/// Whether a value of `len` bytes holds every field a tree of `layout` keeps a summary of.
fn takes(layout: Layout, len: u64) -> bool {
    let holds = |field: Field| u64::from(field.at) + u64::from(field.width) <= len;
    [layout.sum, layout.least_and_greatest].into_iter().flatten().all(holds)
}

/// A write that is open.
#[derive(Clone, Debug)]
struct Write {
    /// The sequence number it is to be committed as, which is every page it writes's stamp.
    seq: Seq,
    /// The trees it has touched, and those it has taken away, which are `None`. The rest are as the commit it
    /// began from has them.
    trees: BTreeMap<Bytes, Option<Tree>>,
    /// What it has done, in order: what its journal record says, for replay to do again.
    done: Vec<Done>,
    /// What the write was when each mark was set, the first set first.
    marks: Vec<Mark>,
    /// Every page it has spilled, in the order they were spilled: its own, reached by nothing published.
    spilled: Vec<u64>,
    /// The pages of the commit before that it read into memory and has spilled since, which it has no longer
    /// in memory to say so: what its commit stops using as if it were still reading them.
    read: Vec<u64>,
    /// Pages of the commit before that its spills stopped using as they wrote, and not by changing them.
    passed: Vec<Extent>,
    /// The extents it took for what its record is to name: trees built aside inside it ([`Db::load_inside`]) and values
    /// too long for a record ([`Db::put`]). Its own, as what it spilled is, and the tree's once a plant or a link it
    /// commits names them.
    taken: Vec<Extent>,
    /// Where in `done` each key put or deleted since the newest mark, and since the last thing done that was neither,
    /// was last put or deleted: what a put or a delete of it again takes the place of (design.md, The record).
    ///
    /// By tree and then by key, each looked for by the bytes a caller passes and shared with what was done: a key done
    /// again asks for nothing, a new one for its bytes once, and a tree's name once (W28).
    latest: BTreeMap<Shared, BTreeMap<Shared, usize>>,
    /// Of each page the write spilled, as its leaf was when it was last read back, the values in pages of their own it
    /// held: what a spill frees of them once that leaf is in memory and none there holds them now.
    loaded: BTreeMap<u64, Vec<Spill>>,
    /// Of each page of a commit before that it loaded to change, as its parent named it, what the page names: the
    /// rests in pages of their own, and the children (W6). What a commit stops using is found from these, and the
    /// page is not read again for it. A page of a commit before is never written while the write is open, so what is
    /// noted of it stays so whatever the write does after, a mark rolled back or a commit refused among it; and it is
    /// asked only of a page the write still reads, as a node in memory or one it spilled.
    noted: Noted,
}

/// What a database has cost since it was made or opened, of what the file it writes does not say ([`Db::costs`]).
#[cfg(debug_assertions)]
#[doc(hidden)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Costs {
    /// The rows its commits' builds hashed, writing a leaf: [`Db::rows_lifted`].
    pub rows_hashed: u64,
    /// The extents its space looked at, each one an operation read of what is free, held out, said to be free or
    /// waiting: [`Space::looked`](crate::space::Space::looked).
    pub extents_looked_at: u64,
    /// The commits that began the space's chain again, writing all of the space, and looking at every extent it has
    /// once, as many commits after as the chain's whole has pages (design.md, What a commit says of the space).
    pub chains_begun_again: u64,
    /// Of the extents looked at, those made free that waited, each once: what commits before stopped using, looked at
    /// by the commit that frees it ([`Space::released`](crate::space::Space::released)).
    pub extents_released: u64,
    /// The extents its commits put in the queue as they read what was dropped whole, a page or a value's run each:
    /// what a drop or a range deleted stopped using, which no page written stands for.
    pub extents_walked: u64,
}

/// What a page names: the rests in pages of their own, each key's then each value's in the order of its cells or its
/// entries, and its children in order.
type Parts = (Vec<Spill>, Vec<Child>);

/// Of each page noted, as its parent named it, what it names.
type Noted = BTreeMap<u64, (Child, Parts)>;

/// What a write was when a mark was set: its trees, and how much it had done, spilled, read and passed.
#[derive(Clone, Default, Debug)]
struct Mark {
    trees: BTreeMap<Bytes, Option<Tree>>,
    done: usize,
    spilled: usize,
    read: usize,
    passed: usize,
}

/// How many pages' worth of nodes a write has in memory before it spills them: 16 MiB of 4 KiB pages.
pub const BOUND: usize = 4096;

/// One thing a write did, as its journal record says it: what replay does again. A delete of a key that is not
/// there, a range delete that took nothing and a drop of a tree that is not there changed nothing, and are not
/// here.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Done {
    /// A value put under a key.
    Put {
        /// The tree, its name shared by everything the write did in it (W28).
        tree: Shared,
        /// The key, shared with where the write looks for a key done again (W28).
        key: Shared,
        /// The value, shared with the row the write holds (W13).
        value: Shared,
    },
    /// A key taken away.
    Delete {
        /// The tree, shared as a put's is.
        tree: Shared,
        /// The key, shared as a put's is.
        key: Shared,
    },
    /// Every key of a range taken away.
    DeleteRange {
        /// The tree.
        tree: Bytes,
        /// The range.
        range: Range,
    },
    /// A tree made.
    Create {
        /// Its name.
        tree: Bytes,
        /// Its layout.
        layout: Layout,
    },
    /// A tree taken away.
    Drop {
        /// Its name.
        tree: Bytes,
    },
    /// A tree given another name.
    Rename {
        /// The name it had.
        from: Bytes,
        /// The name it has.
        to: Bytes,
    },
    /// Two trees given what each other held.
    Swap {
        /// One.
        one: Bytes,
        /// The other.
        other: Bytes,
    },
    /// A value that lies in pages of its own already, put under a key.
    Link {
        /// The tree.
        tree: Bytes,
        /// The key.
        key: Bytes,
        /// Where it lies.
        value: Spill,
    },
    /// Where an epoch ended, put into the epochs tree: what an epoch commit does.
    Ended {
        /// The epoch.
        epoch: u32,
        /// The place of its last commit in the history.
        place: u32,
    },
    /// Bytes put at the end of a key's value.
    Append {
        /// The tree.
        tree: Bytes,
        /// The key.
        key: Bytes,
        /// What was put at the end.
        bytes: Bytes,
    },
    /// A tree built aside, made under a name.
    Plant {
        /// The name.
        tree: Bytes,
        /// The tree.
        planted: Planted,
    },
    /// The write changes how what it writes is stored and not what it means.
    Maintains,
}

/// The extents a write's operation names, each of which it takes out of what is held out: a value's that it links, and
/// those of a tree it plants. Pages of `size` bytes.
#[must_use]
pub fn named(done: &Done, size: u64) -> Vec<Extent> {
    match done {
        Done::Link { value, .. } => vec![(value.page.get(), value.len.div_ceil(size))],
        Done::Plant { planted, .. } => planted.extents().collect(),
        _ => Vec::new(),
    }
}

/// A tree built aside in extents of its own (`load`): its root as the catalog is to hold it, and the extents its pages
/// lie in, each written and synced already, and every page of each a page of it. What a write makes a tree of with
/// [`Db::plant`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Planted {
    /// The root, as a parent would say it. Its interval stamp is its stamp: the commit that plants it says the rest.
    root: Child,
    height: u8,
    layout: Layout,
    summary: [u8; catalog::SUMMARY],
    /// The extents, as an operation carries them ([`Extents`]).
    extents: Bytes,
}

impl Planted {
    /// The tree as a journal record names it, which is with a root.
    fn of(root: &catalog::Entry<'_>, extents: Extents<'_>) -> Planted {
        let (page, checksum, stamp) = root.root.expect("a tree planted has a root");
        let mut summary = [0; catalog::SUMMARY];
        summary[..root.summary.len()].copy_from_slice(root.summary);
        Planted {
            root: Child { page, checksum, stamp, interval: stamp, count: root.count, hash: root.hash },
            height: root.height,
            layout: root.layout,
            summary,
            extents: extents.as_bytes().to_vec(),
        }
    }

    /// What the catalog is to hold of it, with no commit in it.
    fn entry(&self) -> catalog::Entry<'_> {
        catalog::Entry {
            root: Some((self.root.page, self.root.checksum, self.root.stamp)),
            swapped: Seq::NONE,
            height: self.height,
            count: self.root.count,
            hash: self.root.hash,
            created: Seq::NONE,
            layout: self.layout,
            summary: &self.summary[..self.layout.summary()],
        }
    }

    /// The extents its pages lie in, as an operation carries them.
    fn named(&self) -> Extents<'_> {
        Extents::read(&self.extents).expect("a tree planted lies in extents")
    }

    /// The extents its pages lie in: each one's first page and how many pages it is.
    pub fn extents(&self) -> impl Iterator<Item = Extent> + '_ {
        self.named().iter().map(|(first, pages)| (first.get(), pages))
    }

    /// How many keys it holds.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.root.count
    }
}

/// The name of the kernel's own tree of where each epoch ended. A name that begins with a zero byte is the
/// kernel's, and the door refuses one from a caller.
pub const EPOCHS: &[u8] = b"\x00epochs";

/// The name of the kernel's own tree of each feed consumer's cursor: its name, and the last commit it processed, as
/// a sequence number's bytes. A checkpoint keeps the journal for them (`docs/design.md`, Retention).
pub const CURSORS: &[u8] = b"\x00cursors";

impl Done {
    /// What a journal record's operation did, owned: none for an epoch's end, which is no write's.
    #[must_use]
    pub fn of(op: &Op<'_>) -> Option<Done> {
        let owned = |bytes: &[u8]| bytes.to_vec();
        let bound = |bound: Bound<&[u8]>| bound.map(<[u8]>::to_vec);
        Some(match *op {
            Op::Put { tree, key, value } => Done::Put { tree: tree.into(), key: key.into(), value: value.into() },
            Op::Delete { tree, key } => Done::Delete { tree: tree.into(), key: key.into() },
            Op::DeleteRange { tree, start, end } => {
                Done::DeleteRange { tree: owned(tree), range: (bound(start), bound(end)) }
            }
            Op::Create { tree, layout } => Done::Create { tree: owned(tree), layout },
            Op::Drop { tree } => Done::Drop { tree: owned(tree) },
            Op::Rename { from, to } => Done::Rename { from: owned(from), to: owned(to) },
            Op::Swap { one, other } => Done::Swap { one: owned(one), other: owned(other) },
            Op::Ended { epoch, place } => Done::Ended { epoch, place },
            Op::Link { tree, key, value } => Done::Link { tree: owned(tree), key: owned(key), value },
            Op::Append { tree, key, bytes } => Done::Append { tree: owned(tree), key: owned(key), bytes: owned(bytes) },
            Op::Plant { tree, root, extents } => {
                Done::Plant { tree: owned(tree), planted: Planted::of(&root, extents) }
            }
            Op::Maintains => Done::Maintains,
        })
    }

    /// As a journal record carries it.
    #[must_use]
    pub fn op(&self) -> Op<'_> {
        fn bound(bound: &Bound<Bytes>) -> Bound<&[u8]> {
            bound.as_ref().map(Vec::as_slice)
        }
        match self {
            Done::Put { tree, key, value } => Op::Put { tree, key, value },
            Done::Delete { tree, key } => Op::Delete { tree, key },
            Done::DeleteRange { tree, range } => Op::DeleteRange { tree, start: bound(&range.0), end: bound(&range.1) },
            Done::Create { tree, layout } => Op::Create { tree, layout: *layout },
            Done::Drop { tree } => Op::Drop { tree },
            Done::Rename { from, to } => Op::Rename { from, to },
            Done::Swap { one, other } => Op::Swap { one, other },
            Done::Ended { epoch, place } => Op::Ended { epoch: *epoch, place: *place },
            Done::Link { tree, key, value } => Op::Link { tree, key, value: *value },
            Done::Append { tree, key, bytes } => Op::Append { tree, key, bytes },
            Done::Plant { tree, planted } => Op::Plant { tree, root: planted.entry(), extents: planted.named() },
            Done::Maintains => Op::Maintains,
        }
    }
}

/// A commit: the root of its catalog, if it has any tree, how many levels the catalog has, and where what it
/// says of the file's space is. Its number is its place among the commits.
#[derive(Clone, Copy, Debug)]
struct Commit {
    /// Its sequence number.
    seq: Seq,
    catalog: Option<Under>,
    height: u8,
    /// The file's space as of the commit, written whole after its trees: none for the database before anything
    /// was committed, whose space is a file of its header page and nothing else.
    space: Option<Spill>,
}

/// Where a commit begins in the file: the root of its catalog as a parent would say it, and how many levels the
/// catalog has. It is for something that reads the file without the kernel, to know where to begin.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Root {
    /// The catalog's root: its page, its checksum, its stamp, how many trees it names and their entries' hash.
    pub child: Child,
    /// How many levels the catalog has: one if its root is a leaf.
    pub height: u8,
}

/// A database: its commits and the write that is open, over a page store.
#[derive(Debug)]
pub struct Db<F: File> {
    store: Access<F>,
    kept: Kept,
    commits: Vec<Commit>,
    /// The trees found in one catalog, by name, and that a name is not in it (R6): the catalog's root as its
    /// parent says it, which is what it holds, and what was found under each name asked for. A read finds its tree
    /// here before it searches the catalog again; another catalog's root empties it.
    found: Found,
    /// How many times a catalog has been searched for a name.
    searched: u64,
    /// How many pages have been turned into rows or entries in memory.
    as_rows: u64,
    /// How many bytes walks have copied to make the keys they gave.
    key_bytes: u64,
    /// How many pages gets have gone into to search them ([`Db::pages_searched`]).
    gone_into: u64,
    /// How many cells of leaves keys asked for together have been looked for among ([`Db::cells_looked_at`]).
    looked: u64,
    /// How many times a key was ordered against a page's prefix ([`Db::prefixes_ordered`]).
    prefixes: u64,
    /// How many separators a key was ordered against where they lie in a branch held as its page
    /// ([`Db::separators_ordered`]).
    separators: u64,
    /// Whether a get reads a leaf that is believed and not kept by parts ([`Db::read_leaves_in_parts`]).
    in_parts: bool,
    /// The bytes the parts of such a leaf are copied into, each where it lies in its page.
    parts: Bytes,
    /// Where a walk of a leaf held as its bytes puts each key together (W45): asked for once, and lent to each walk.
    key_walked: Bytes,
    /// How many pages the walk under way has gone into ([`Db::goes_into`]).
    pages_walked: u64,
    /// The leaf last read by parts: read again before another is, it is read whole and kept.
    parted: Option<u64>,
    /// What each handle holds: the commit's place among the commits.
    held: BTreeMap<u64, usize>,
    /// How many handles have been given.
    handles: u64,
    write: Option<Write>,
    /// A commit replayed into memory to be read, once it has all it is to have ([`Db::end_replay`]): no write is open
    /// then, so nothing can change it, and a read at [`At::Writing`] is of it.
    replayed: Option<Write>,
    /// Which pages are free, and which wait to be.
    space: Space,
    /// Subtrees a commit stopped using whole, which nothing has read since: the commit, the subtree's root as
    /// its parent said it, and its level. Their pages wait as the queue's do, and are put in it as they are read.
    /// Its order is said in the chain: what stays keeps its place and what comes goes at the end, so it is only
    /// pushed, popped from its end, kept in part or replaced whole, and a follower walks the subtrees as the writer did.
    dropped: Vec<(u64, Child, u8)>,
    /// What the newest commit this process has the space of said of it, and the chain it said it in.
    said: Option<chain::Said>,
    /// Where the commit being made is putting its pages.
    plan: Plan,
    /// How many times a read of what was dropped was put off.
    put_off: u64,
    /// The most rounds of taking pages any commit's chain has taken, of the [`chain::ROUNDS`] it is given.
    rounds: usize,
    /// Whether what a write leaves small is joined as it was before a join that the cut gives back was left alone:
    /// the old rule, kept for a check to measure the new one against (`Db::join_as_before`).
    join_as_before: bool,
    /// How many joins by the old rule wrote the two pages they read, which by the new one none may: counted only in
    /// a build with checks.
    joins_cut_back: u64,
    /// How many nodes joins made of more than two: counted only in a build with checks.
    joins_of_more: u64,
    /// How many places where what joins made met were taken away by settling what a join of branches put side by
    /// side: counted only in a build with checks.
    met_settled_away: u64,
    /// How many pages beside a small node a write has read to weigh a join.
    neighbours_read: u64,
    /// The oldest commit held from outside this process, if any is: the checkpoint before the newest, which a
    /// recovery may have to start from.
    floor: Option<Seq>,
    /// After which commit a page is born in no checkpoint's tree, and is young: the later of the newest checkpoint and
    /// the noted word. None for no page young.
    young_after: Option<Seq>,
    /// The oldest commit another process's reader holds, if any does: what a young page waits for, with the roots this
    /// process keeps and the newest commit.
    young_floor: Option<Seq>,
    /// How many pages' worth a write has in memory before it spills it.
    bound: usize,
    /// What reads have touched, if they are being tracked.
    tracking: Option<Ranges>,
    /// Whether a write was abandoned and no commit has been followed since.
    abandoned: bool,
    /// How many bytes have been brought into the memory of the write that is open, put or read or made there, since
    /// what it has was last counted ([`Db::held_pages`]), or since it began: no less than what it has grown by.
    brought: usize,
    /// How many pages the write that is open had in memory when it was last counted, none when it began; or nothing,
    /// if it has since been given what it had at a mark, which is not what was counted. With `brought` it is what
    /// the write can have at the most, and a write that cannot be past its bound is not counted to see (W36).
    weighed: Option<usize>,
    /// Whether a sync of what a load inside a write filled failed, and no one has been told ([`Db::sync_failed`]).
    sync_failed: bool,
    /// What the count of a commit's pages from its cuts was held to: [`Wholes`].
    #[cfg(debug_assertions)]
    wholes: Wholes,
    /// Whether a build's pages are written a page at a time: [`Db::write_by_page`].
    #[cfg(debug_assertions)]
    by_page: bool,
    /// What a commit noted of the pages of the commit before that it loaded as it built, the catalog's, with the write
    /// taken out to be built from: found from as the write's own note is (W6). It is kept until the next write begins,
    /// since a commit refused and made again keeps in memory the catalog it loaded, and loads it no more.
    noted_building: Noted,
    /// How many pages its builds laid were held to their structure as they were written: [`Db::laid_held`].
    #[cfg(debug_assertions)]
    laid_held: u64,
    /// How many pages its builds have written, and in how many runs: [`Db::runs_written`].
    #[cfg(debug_assertions)]
    runs_written: (u64, u64),
    /// Of the last commit's space chain, the rounds of taking its pages and the pages the first round took:
    /// [`Db::chain_rounds`].
    #[cfg(debug_assertions)]
    chain_rounds: (u64, u64),
    /// How many pages finding what its commits stop using has read, of those the write that made each had loaded and
    /// of the rest: [`Db::left_read`].
    #[cfg(debug_assertions)]
    left_read: (u64, u64),
    /// How many leaves held as bytes a commit's finding of what it stops using reached: [`Db::reached_laid`].
    #[cfg(debug_assertions)]
    reached_laid: u64,
    /// How many cells of leaves held as bytes a commit read to find what waits for a place and what lies elsewhere:
    /// [`Db::cells_read`].
    #[cfg(debug_assertions)]
    cells_read: u64,
    /// How many leaves were loaded to be held as bytes, and how many times their cells were walked for it:
    /// [`Db::leaf_walks`].
    #[cfg(debug_assertions)]
    leaf_walks: (u64, u64),
    /// [`Db::entries_laid`].
    entries_laid: u64,
    /// [`Db::asked_after`].
    asked_after: u64,
    /// [`Db::entries_gone_over`].
    entries_gone_over: u64,
    /// How many of its commits began the space's chain again, writing it whole: [`Db::costs`].
    #[cfg(debug_assertions)]
    begun_again: u64,
    /// How many extents its commits put in the queue as they read what was dropped whole: [`Db::costs`].
    #[cfg(debug_assertions)]
    walked: u64,
    /// How many times a write has been weighed against its bound, by a walk of all it has: [`Db::weighings`].
    #[cfg(debug_assertions)]
    weighings: u64,
    /// Whether a write holds a leaf it changes as rows: [`Db::write_by_rows`].
    #[cfg(debug_assertions)]
    by_rows: bool,
    /// How many bytes changes to leaves in memory have moved, and the most one has: [`Db::bytes_moved`].
    #[cfg(debug_assertions)]
    moved: (u64, u64),
    /// How many rows the commits' builds have hashed: [`Db::rows_lifted`].
    #[cfg(debug_assertions)]
    lifted: u64,
    /// In the crate's own tests, whether a leaf written of rows is laid under one byte less of prefix than its keys
    /// share: a leaf the format reads and the writer never lays.
    #[cfg(test)]
    lay_otherwise: bool,
    /// In the crate's own tests, how many leaves a write that holds leaves as bytes has loaded to change as rows.
    #[cfg(test)]
    changed_as_rows: u64,
    /// Of what its commits have written, the chain's: [`Db::chain_written`].
    #[cfg(debug_assertions)]
    chain_written: (u64, u64, u64, u64),
}

/// What a build with debug assertions held the count of each commit's pages from its cuts to: the count of every
/// page built whole, which reads only what is in memory. It is for a check. The whole count covers the commits whose
/// pages are all in memory; for the rest, the pass that writes, which places exactly the pages counted, is what holds
/// the count.
#[cfg(debug_assertions)]
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wholes {
    /// Whether each commit is counted whole too.
    pub on: bool,
    /// The commits whose two counts were compared.
    pub compared: u64,
    /// The commits whose whole count needed what only the file had, and so was not made.
    pub skipped: u64,
}

/// Where a commit's pages go. They are counted first, since the smallest free extent that holds them all is
/// found by their count, and then written.
#[derive(Default, Debug)]
struct Plan {
    /// Whether pages are being counted and nothing written.
    counting: bool,
    /// How many pages it has that go one at a time: its leaves and branches, and what spills into one page.
    count: u64,
    /// How many pages each run of more than one has: a key or a value that spills into several.
    values: Vec<u64>,
    /// What is left of the runs the commit was given for its pages that go one at a time, in the order they
    /// are filled.
    runs: Vec<Extent>,
    /// The runs kept for what spills into several pages, each as long as one of them, where the commit was
    /// not given one run for everything.
    kept: Vec<Extent>,
    /// Every run the commit took, from free space or the end of the file: if it fails, they are free.
    taken: Vec<Extent>,
    /// Pages the commit wrote and then had no use for.
    unused: Vec<Extent>,
    /// Pages of the commit before that it stopped using as it wrote, and not by changing them.
    passed: Vec<Extent>,
    /// Whether what is written is a tree built aside, into `runs` and nowhere else.
    staging: bool,
    /// How many pages have been placed, writing.
    placed: u64,
    /// Whether, counting, every page is built as it would be written: how pages were counted before they were counted
    /// from their cuts, kept as what that count is held to, in a build that checks itself.
    whole: bool,
    /// The pages laid out, by where each was placed, to be written once the build is done: a run of them one after
    /// another in one call ([`Db::put_out`]).
    pages: BTreeMap<u64, Vec<u8>>,
    /// Which of them are leaves and branches the build laid: what the store is told is well formed as it is written
    /// (W26). The rest are bytes of values and of keys, and heads.
    laid: Vec<u64>,
    /// The rests of long keys it keeps where they lie, by their first page: what the commit carries on of a leaf
    /// it read, as it carries on a value left where it lies.
    rests: BTreeMap<u64, Spill>,
    /// How many leaves and branches it placed: each pass places the same ones.
    #[cfg(debug_assertions)]
    nodes: u64,
    /// How many of them it laid out: none, counting from the cuts, and each once otherwise.
    #[cfg(debug_assertions)]
    laid_out: u64,
}

/// What a write's trees have of the commit before it.
#[derive(Default, Debug)]
struct Had {
    /// The pages they still have as pages: pushed as they are met, sorted once all are, and then asked by a search
    /// ([`Had::keeps`]). A set took an insert a page, some fifty to a branch in memory (W25).
    kept: Vec<u64>,
    /// The pages their nodes in memory were read from.
    read: BTreeSet<u64>,
    /// The first page of each value that lies in pages of its own and is carried on, unchanged, or its head.
    carried: BTreeSet<u64>,
    /// The runs of values the write appended to that stay where they lie: from the first page of each, how many of
    /// its pages do. A run's last page may not, when it was the value's last and was not full.
    runs: BTreeMap<u64, u64>,
    /// The pages the write spilled.
    spilled: BTreeSet<u64>,
    /// Of each branch in memory that has still the page it was read from (W38, W39), a page of a commit before: what
    /// that page says of each child the write read under it, in order. Every other entry of it is the page its own
    /// page names there, which the write has as it was: none of those is among [`Had::kept`], and none is asked
    /// after (W38b).
    stands: BTreeMap<u64, Vec<Child>>,
    /// In a build with checks: that every entry of every branch is gone into, as before W38b, to hold what is found
    /// so to what is found by passing over ([`Db::left`]).
    #[cfg(debug_assertions)]
    every_entry: bool,
}

impl Had {
    /// Whether the write's trees still have `page` as a page. Asked once [`Had::kept`] is sorted.
    fn keeps(&self, page: u64) -> bool {
        debug_assert!(self.kept.is_sorted(), "the pages kept are sorted before one is asked for");
        self.kept.binary_search(&page).is_ok()
    }
}

/// What a commit stops using of the commit before it: pages, and subtrees that went whole, each the root as
/// its parent said it and its level.
#[derive(Default, Debug, PartialEq)]
struct Left {
    freed: Vec<Extent>,
    /// Of the pages it frees, those born after every checkpoint held: young.
    young: Vec<Extent>,
    dropped: Vec<(Child, u8)>,
    /// The pages the write spilled that its trees still reach.
    live: BTreeSet<u64>,
}

/// How many of the `pages` pages from `first` are among `live`, which has some from the first on and none after those.
fn kept_of(live: &BTreeSet<u64>, first: u64, pages: u64) -> u64 {
    let (mut least, mut most) = (0, pages);
    while least < most {
        let before = (least, most);
        let half = u64::midpoint(least, most);
        if live.contains(&(first + half)) {
            least = half + 1
        } else {
            most = half
        }
        debug_assert!(least <= most && (least, most) != before, "each probe narrows the possible prefix lengths");
    }
    least
}

/// What a write took of its own that no plant or link it does names, in extents some of which are of no pages.
fn unnamed(write: &Write, size: u64) -> Vec<Extent> {
    let mut planted: Vec<Extent> = write.done.iter().flat_map(|done| named(done, size)).collect();
    planted.sort_unstable();
    // What lies between what is named of each, some of it none.
    let mut left = Vec::new();
    for &(first, pages) in &write.taken {
        let (mut at, end) = (first, first + pages);
        for &(named, many) in &planted {
            left.push((at, named.clamp(at, end) - at));
            at = (named + many).clamp(at, end);
        }
        left.push((at, end - at));
    }
    left
}

/// How many bytes the rows of a leaf are.
fn bytes_of(rows: &[Row]) -> usize {
    rows.iter().map(|(key, value)| key.len() + value.in_memory()).sum()
}

/// How many bytes what is in memory under a node is, itself among it: a leaf its rows, however many, since it is not
/// cut into pages until it is written, and a branch a page of `page`. Rounded leaf by leaf it would be more than was
/// brought in.
fn in_memory(node: &Node, page: usize) -> usize {
    match node {
        Node::Page(_) => 0,
        Node::Leaf(rows, _) => bytes_of(rows),
        Node::Laid(laid, _) => laid.bytes(),
        Node::Branch(entries, _) => page + entries.iter().map(|(_, child)| in_memory(child, page)).sum::<usize>(),
        Node::Over(over, _) => page + over.read().iter().map(|(_, child)| in_memory(child, page)).sum::<usize>(),
    }
}

/// What the values of the leaves in memory under `node` hold of pages of their own, as far as a leaf says it: the first
/// page of each that lies in them, or its head, and every page of the runs one appended to keeps.
fn value_held(value: &Value, held: &mut BTreeSet<u64>) {
    match value {
        Value::Here(_) | Value::Hashed(..) => {}
        Value::There(rest) => drop(held.insert(rest.page.get())),
        Value::Grown(grown) => {
            held.extend(grown.kept.iter().flat_map(|run| run.page.get()..run.page.get() + run.pages))
        }
    }
}

fn values_held(node: &Node, held: &mut BTreeSet<u64>) {
    match node {
        Node::Page(_) => {}
        Node::Leaf(rows, _) => rows.iter().for_each(|(_, value)| value_held(value, held)),
        // Its values held beside it, appended to, keep runs of pages as a row's do. They are read from its cells, and
        // no row is made of it (W6); a build with checks makes the rows and holds what was found to theirs.
        Node::Laid(laid, _) => {
            #[cfg(debug_assertions)]
            let before = held.clone();
            laid.elsewhere().for_each(|value| value_held(&value, held));
            #[cfg(debug_assertions)]
            {
                let mut rows = before;
                values_held(&node.clone().by_rows(), &mut rows);
                assert_eq!(*held, rows, "a leaf's values held elsewhere are its rows'");
            }
        }
        Node::Branch(entries, _) => entries.iter().for_each(|(_, child)| values_held(child, held)),
        Node::Over(over, _) => over.read().iter().for_each(|(_, child)| values_held(child, held)),
    }
}

/// How many bytes a key takes in a page after a prefix of `prefix` bytes, and a value.
fn sizes(key: &[u8], value: Option<&Value>, prefix: usize, limits: Limits) -> usize {
    let key = key.len() - prefix;
    let key = key.min(limits.key) + if key > limits.key { Spill::BYTES } else { 0 };
    key + value.map_or(0, |value| value.in_cell(limits))
}

/// Whether a node in memory holds no row: a leaf with none, or a branch of such nodes. A page holds some.
fn holds_nothing(node: &Node) -> bool {
    match node {
        Node::Page(_) => false,
        Node::Leaf(rows, _) => rows.is_empty(),
        Node::Laid(laid, _) => laid.is_empty(),
        Node::Branch(entries, _) => entries.iter().all(|(_, child)| holds_nothing(child)),
        // An entry not read is a page, which holds some.
        Node::Over(over, _) => {
            over.read().len() == over.len() && over.read().iter().all(|(_, child)| holds_nothing(child))
        }
    }
}

/// The entries of a branch in memory that are written: an entry whose node holds nothing is not.
fn written(entries: &[(Sep, Node)]) -> impl DoubleEndedIterator<Item = &(Sep, Node)> {
    entries.iter().filter(|(_, child)| !holds_nothing(child))
}

/// The separators a branch in memory is written with: those of its written entries, the first under `fence`, the
/// separator its parent has for it.
fn fenced<'a>(entries: &'a [(Sep, Node)], fence: &'a [u8]) -> Vec<&'a [u8]> {
    written(entries).enumerate().map(|(at, (key, _))| if at == 0 { fence } else { key.as_slice() }).collect()
}

/// How many bytes of a page a node in memory would take if it were one page, by what it holds itself.
fn weight(node: &Node, size: usize, wide: usize) -> usize {
    let limits = Limits::of(size);
    let shared = |first: &[u8], last: &[u8]| common(first, last).min(limits.prefix);
    match node {
        Node::Page(_) => 0,
        Node::Leaf(rows, _) => {
            let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return 0 };
            let prefix = shared(&first.0, &last.0);
            let cell = |(key, value): &Row| 7 + sizes(key, Some(value), prefix, limits);
            18 + prefix + rows.iter().map(cell).sum::<usize>()
        }
        // The bytes the writer lays for its cells, as many as the page's but for the room left between.
        Node::Laid(laid, _) => laid.weight(),
        Node::Branch(entries, _) => {
            // A branch of entries none of which is written is nothing: it is not small, and nothing beside it
            // is read to be joined to it.
            let (Some(first), Some(last)) = (written(entries).next(), written(entries).next_back()) else { return 0 };
            let prefix = shared(first.0.as_slice(), last.0.as_slice());
            let entry = |(key, _): &(Sep, Node)| 5 + Child::BYTES + wide + sizes(key, None, prefix, limits);
            20 + prefix + written(entries).map(entry).sum::<usize>()
        }
        // Every entry of it written, it takes what its page takes: the page was laid for these separators. With a
        // child that holds nothing it is weighed entry by entry, as it will be written.
        Node::Over(over, _) if over.read().iter().all(|(_, child)| !holds_nothing(child)) => {
            debug_assert_eq!(
                over.weight(),
                weight(&node.clone().by_rows(), size, wide),
                "a branch held as its page weighs what its entries weigh"
            );
            over.weight()
        }
        Node::Over(..) => weight(&node.clone().by_rows(), size, wide),
    }
}

/// A sequence number as the key of what waits for the commit it is: one number, ordered as the numbers are.
fn key(seq: Seq) -> u64 {
    u64::from_le_bytes(seq.to_bytes())
}

/// What is answered when the file can hold no more pages.
const FULL: Error = Error::Store(store::Error::System(crate::system::Fault::Full));

/// How many pages of dropped subtrees a commit reads, to put them and what is under them in the queue.
const WALKS: usize = 64;

/// A catalog, by its root as its parent says it, and what was found in it under each name asked for.
type Found = (Option<(PageNumber, u32, Seq)>, Vec<(Bytes, Option<Tree>)>);

/// How many names a database keeps what it found under in one catalog.
const FOUND: usize = 16;

/// The first commit's epoch. Sessions and their epochs arrive with the journal.
const EPOCH: u32 = 1;

fn common(one: &[u8], other: &[u8]) -> usize {
    one.iter().zip(other).take_while(|(one, other)| one == other).count()
}

fn after_start(range: &Range, key: &[u8]) -> bool {
    match &range.0 {
        Bound::Included(start) => key >= start.as_slice(),
        Bound::Excluded(start) => key > start.as_slice(),
        Bound::Unbounded => true,
    }
}

fn before_end(range: &Range, key: &[u8]) -> bool {
    match &range.1 {
        Bound::Included(end) => key <= end.as_slice(),
        Bound::Excluded(end) => key < end.as_slice(),
        Bound::Unbounded => true,
    }
}

/// Whether every key from `low` up to but not `high` is in `range`: `high` of `None` is no upper end.
fn covers(range: &Range, low: &[u8], high: Option<&[u8]>) -> bool {
    covered(range, low, high) == (true, true)
}

/// Whether the keys from `low` up to but not `high` begin in `range`, and whether they end in it.
fn covered(range: &Range, low: &[u8], high: Option<&[u8]>) -> (bool, bool) {
    let to = match (&range.1, high) {
        (Bound::Unbounded, _) => true,
        (_, None) => false,
        (Bound::Included(end) | Bound::Excluded(end), Some(high)) => high <= end.as_slice(),
    };
    (after_start(range, low), to)
}

/// Whether no key from `low` up to but not `high` is in `range`.
fn misses(range: &Range, low: &[u8], high: Option<&[u8]>) -> bool {
    let below = match &range.0 {
        Bound::Included(start) | Bound::Excluded(start) => high.is_some_and(|high| high <= start.as_slice()),
        Bound::Unbounded => false,
    };
    let above = match &range.1 {
        Bound::Included(end) => low > end.as_slice(),
        Bound::Excluded(end) => low >= end.as_slice(),
        Bound::Unbounded => false,
    };
    below || above
}

/// What is collected from a walk came in order, or the walk is of a file the kernel did not write: nothing holds a page's
/// keys to the separators over it, so one such can lead to the same page sixty times over, and again at each level, and
/// what a walk gives is then bounded by nothing. A list of it ends at the first that does not come after the one before.
fn rising(in_order: bool) -> Result<(), Error> {
    if in_order { Ok(()) } else { Err(Error::NotTheTree(Malformed::Reserved)) }
}

/// The store, to be changed through: only a tree's own is. One readers share is read and never written, so whatever
/// would write it, or move the tree to another commit, is refused.
fn own<F: File>(store: &mut Access<F>) -> Result<&mut Store<F>, Error> {
    match store {
        Access::Own(store) => Ok(store),
        Access::Shared(_) => Err(Error::Reading),
    }
}

/// What a count from the cuts placed, held to having laid out none of it: how many leaves and branches it placed,
/// which every pass after it places too.
#[cfg(debug_assertions)]
fn laid_out_by_the_cuts(plan: &Plan) -> u64 {
    assert_eq!(plan.laid_out, 0, "counting from the cuts lays out no page");
    plan.nodes
}

/// Hold a pass that wrote to having laid out each leaf and branch once, as many as the count from the cuts placed.
#[cfg(debug_assertions)]
fn laid_out_once(plan: &Plan, nodes: u64) {
    assert_eq!((plan.nodes, plan.laid_out), (nodes, nodes), "each leaf and branch counted is laid out once");
}

impl<F: File> Db<F> {
    /// Make a database in a file that holds none.
    ///
    /// # Errors
    ///
    /// What [`Store::create`] refuses.
    pub fn create(file: F, page_size: u32, database: Database) -> Result<Db<F>, Error> {
        Ok(Db::over(Access::Own(Store::create(file, page_size, database)?)))
    }

    /// The database a file another process made holds, with nothing yet known of what is committed in it: the
    /// commits it has are [followed](Db::follow) as the lock file says them.
    ///
    /// # Errors
    ///
    /// What [`Store::open`] refuses.
    pub fn open(file: F) -> Result<Db<F>, Error> {
        Ok(Db::over(Access::Own(Store::open(file)?)))
    }

    /// A tree to read through a store its hold's readers share ([`Store::reading`]), with nothing yet known of
    /// what is committed: a read follows a commit's root ([`Db::follow_root`]) and reads it. It is never written:
    /// a write begun on it panics at its first change of the store.
    #[must_use]
    pub fn shared(store: Rc<Store<F>>) -> Db<F> {
        Db::over(Access::Shared(store))
    }

    /// Have a get read a leaf by parts where it may (R13): one that was summed whole and held to its structure
    /// before and is not among the pages kept is not copied whole again, but its header, its prefix and its slots,
    /// then the cells its search looks at, then the cell found. It is for a reader whose slot holds the commit it
    /// reads, so that no page of it is given out again while it reads: a page read in parts is copied at several
    /// moments, and one that changed between them would be read as neither what it was nor what it became.
    pub fn read_leaves_in_parts(&mut self) {
        self.in_parts = true;
    }

    fn over(store: Access<F>) -> Db<F> {
        let none = Commit { seq: Seq::NONE, catalog: None, height: 0, space: None };
        Db {
            store,
            kept: Kept::default(),
            commits: vec![none],
            found: (None, Vec::new()),
            searched: 0,
            as_rows: 0,
            key_bytes: 0,
            gone_into: 0,
            looked: 0,
            prefixes: 0,
            separators: 0,
            in_parts: false,
            parts: Vec::new(),
            key_walked: Vec::new(),
            pages_walked: 0,
            parted: None,
            held: BTreeMap::new(),
            handles: 0,
            write: None,
            replayed: None,
            space: Space::new(),
            dropped: Vec::new(),
            said: None,
            plan: Plan::default(),
            put_off: 0,
            rounds: 0,
            join_as_before: false,
            joins_cut_back: 0,
            joins_of_more: 0,
            met_settled_away: 0,
            neighbours_read: 0,
            floor: None,
            young_after: None,
            young_floor: None,
            bound: BOUND,
            tracking: None,
            abandoned: false,
            brought: 0,
            weighed: None,
            sync_failed: false,
            #[cfg(debug_assertions)]
            wholes: Wholes { on: true, compared: 0, skipped: 0 },
            #[cfg(debug_assertions)]
            by_page: false,
            noted_building: BTreeMap::new(),
            #[cfg(debug_assertions)]
            runs_written: (0, 0),
            #[cfg(debug_assertions)]
            laid_held: 0,
            #[cfg(debug_assertions)]
            chain_rounds: (0, 0),
            #[cfg(debug_assertions)]
            left_read: (0, 0),
            #[cfg(debug_assertions)]
            reached_laid: 0,
            #[cfg(debug_assertions)]
            cells_read: 0,
            #[cfg(debug_assertions)]
            leaf_walks: (0, 0),
            entries_laid: 0,
            asked_after: 0,
            entries_gone_over: 0,
            #[cfg(debug_assertions)]
            begun_again: 0,
            #[cfg(debug_assertions)]
            walked: 0,
            #[cfg(debug_assertions)]
            weighings: 0,
            #[cfg(debug_assertions)]
            by_rows: false,
            #[cfg(debug_assertions)]
            moved: (0, 0),
            #[cfg(debug_assertions)]
            lifted: 0,
            #[cfg(test)]
            lay_otherwise: false,
            #[cfg(test)]
            changed_as_rows: 0,
            #[cfg(debug_assertions)]
            chain_written: (0, 0, 0, 0),
        }
    }

    /// The page store, for a check to look at.
    #[must_use]
    pub fn store(&self) -> &Store<F> {
        &self.store
    }

    /// What each commit's count from its cuts was held to, so far.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn wholes(&self) -> Wholes {
        self.wholes
    }

    /// Whether each commit is counted whole too, for a check that the build that checks itself asks the system
    /// for what the build that does not asks, and no more.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn count_whole(&mut self, on: bool) {
        self.wholes.on = on;
    }

    /// Whether a build's pages are written a page at a time, as they were before a run of them was one call: for a
    /// check that the file comes to the same bytes either way.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn write_by_page(&mut self, by_page: bool) {
        self.by_page = by_page;
    }

    /// How many pages its builds have written since it was made or opened, and in how many runs of them one after
    /// another in the file, each build's runs counted apart: what it has asked the system to write, in a call for
    /// each run.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn runs_written(&self) -> (u64, u64) {
        self.runs_written
    }

    /// How many leaves and branches its builds laid were held to their structure as they were written, since it was
    /// made or opened: every one a build with checks writes, the store that laid them being spared the pass when it
    /// reads them back (W26).
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn laid_held(&self) -> u64 {
        self.laid_held
    }

    /// How many pages finding what its commits stop using has read again, since it was made or opened: of those the
    /// write had loaded and noted, read in a build with checks to hold what was noted to the page, and of the rest,
    /// which a commit reads to find what they name (W6).
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn left_read(&self) -> (u64, u64) {
        self.left_read
    }

    /// How many leaves held as bytes a commit, finding what it stops using, reached through the write's trees: each
    /// read for the values that lie in pages of their own from its cells, with no row made of it (W6).
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn reached_laid(&self) -> u64 {
        self.reached_laid
    }

    /// How many cells of leaves held as bytes its commits read to find what of each waits for a place, what rests
    /// of long keys lie where they lie, and what values lie elsewhere (W18): none of a leaf that holds no value
    /// beside it and no long key, for the first two, and each cell once for the third.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn cells_read(&self) -> u64 {
        self.cells_read
    }

    /// How many leaves were loaded to be held as bytes, and how many times their cells were walked to load them
    /// (W19): once each where the leaf's structure is held already, as it is after a read of it, and twice where it
    /// is not, the second to hold it to what a read would.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn leaf_walks(&self) -> (u64, u64) {
        self.leaf_walks
    }

    /// How many entries of branches the commits of this store have laid one by one, since it was opened: a separator
    /// read, weighed for a cut and laid, with what its entry says of its child. A branch written over the separators
    /// it was read with lays none (W38).
    #[must_use]
    pub fn entries_laid(&self) -> u64 {
        self.entries_laid
    }

    /// How many pages of the commits before them the commits of this store have asked after, since it was opened, to
    /// find what they stop using: whether the write still has the page, read it to write it again, or let it go with
    /// everything under it. Each page a write read is asked after, and of a page read each child.
    #[must_use]
    pub fn asked_after(&self) -> u64 {
        self.asked_after
    }

    /// How many entries of branches writes were given in memory and their commits went over: one for each entry of a
    /// branch read into memory entry by entry, and one for each entry of a branch in memory that a commit looks at
    /// as it joins what is small, fences anew, finds what the write reaches, and writes (W39). A count, for a
    /// check that a write passing through a branch has of it what it read, and its commit goes over that.
    #[must_use]
    pub fn entries_gone_over(&self) -> u64 {
        self.entries_gone_over
    }

    /// What it has cost since it was made or opened, of what the file it writes does not say: for a check that each is
    /// bounded by what a commit changed (`cost.run-by-what-it-changed`), in a build with checks.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn costs(&self) -> Costs {
        Costs {
            rows_hashed: self.lifted,
            extents_looked_at: self.space.looked(),
            chains_begun_again: self.begun_again,
            extents_released: self.space.released(),
            extents_walked: self.walked,
        }
    }

    /// Whether a write holds a leaf it changes as rows, as it did before it held one as its page's bytes: for a check
    /// that the two come to the same, and for a count of what each moves.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn write_by_rows(&mut self, by_rows: bool) {
        self.by_rows = by_rows;
    }

    /// How many rows the builds of its commits have hashed, writing a leaf: for a count that a leaf held as bytes is
    /// not hashed again, its hash moved by its changes.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn rows_lifted(&self) -> u64 {
        self.lifted
    }

    /// How many times a write of its has been weighed against its bound, which is a walk of everything the write
    /// has in memory: for a count that a write is weighed only when what it has could be past the bound (W36).
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn weighings(&self) -> u64 {
        self.weighings
    }

    /// Whether a write holds leaves it changes as rows.
    fn holds_rows(&self) -> bool {
        #[cfg(debug_assertions)]
        return self.by_rows;
        #[cfg(not(debug_assertions))]
        false
    }

    /// How many bytes changes to leaves in memory have moved since it was made or opened, and the most one change has:
    /// of a leaf held as bytes, the cells and slots after a change's place, and a buffer's cells where it is laid
    /// again; of one held as rows, the rows after a change's place, each the size of a row. The copy a page is when a
    /// write first changes it is not among them.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn bytes_moved(&self) -> (u64, u64) {
        self.moved
    }

    /// That a change moved `bytes`.
    #[allow(clippy::unused_self, reason = "a build with checks counts it")]
    fn moved(&mut self, bytes: usize) {
        #[cfg(debug_assertions)]
        {
            self.moved.0 += bytes as u64;
            self.moved.1 = self.moved.1.max(bytes as u64);
        }
        let _ = bytes;
    }

    /// A leaf that holds nothing, as a write holds one: a buffer of no cells, or no rows.
    fn empty_leaf(&self) -> Node {
        match self.holds_rows() {
            true => Node::Leaf(Rc::default(), Read::default()),
            false => {
                let buffer = Buffer::lay(&[], self.store.page_size()).expect("nothing fits a page");
                Node::Laid(Laid::one(buffer, 0), Read::default())
            }
        }
    }

    /// How many times a catalog has been searched for a name: once for each name a read asks of in one catalog, and
    /// not once a read (R6).
    #[must_use]
    pub fn catalog_searches(&self) -> u64 {
        self.searched
    }

    /// How many pages have been turned into rows or entries in memory since it was made or opened: what a write does
    /// to a branch it changes under, and no read does, which walks a page where the store has it (R8). A leaf a write
    /// holds as its page's bytes is not counted.
    #[must_use]
    pub fn pages_as_rows(&self) -> u64 {
        self.as_rows
    }

    /// How many bytes walks of pages have copied to make the keys they gave, since it was made or opened: a leaf's
    /// prefix once for the leaf, and of each key what its cell has after that (R14). A key's rest that lies elsewhere
    /// is not counted.
    #[must_use]
    pub fn key_bytes_copied(&self) -> u64 {
        self.key_bytes
    }

    /// How many pages gets have gone into to search them, since it was made or opened: one for each page of a get's
    /// path, kept or not, and for keys asked for together ([`Db::get_many_with`]) one for each page on their paths,
    /// however many of them are under it (E4). A node a write holds in memory is not a page, and is not counted.
    #[must_use]
    pub fn pages_searched(&self) -> u64 {
        self.gone_into
    }

    /// How many times a key searched for has been ordered against the prefix the keys of a page share, since it
    /// was made or opened: of a page of the store, of a branch a write holds as its page and of a leaf it holds as
    /// its page's bytes. A search of a page orders its key against the prefix once, and each key it looks at by
    /// what its cell holds past the prefix (W40).
    #[must_use]
    pub fn prefixes_ordered(&self) -> u64 {
        self.prefixes
    }

    /// How many separators a key has been ordered against where they lie in the page of a branch a write holds as
    /// its page, since this database was opened: what a search of such a branch reads of its page beyond what the
    /// first bytes of its separators, kept in order beside it, do not tell (W41).
    #[must_use]
    pub fn separators_ordered(&self) -> u64 {
        self.separators
    }

    /// How many cells of leaves have been looked at for keys asked for together ([`Db::get_many_with`]), since it
    /// was made or opened: each cell a key of the list was ordered against, in a leaf that has several of the
    /// list's keys. A key alone in its leaf is got as a get gets it, and is not counted.
    #[must_use]
    pub fn cells_looked_at(&self) -> u64 {
        self.looked
    }

    /// Of what [`Db::runs_written`] counts, the space chain's, since it was made or opened: the commits that wrote a
    /// chain, those of them whose chain lay whole from the page past the last the commit wrote on (W3b), the
    /// chain's pages, and the runs they added to the commit's own, which are the calls the chain cost.
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn chain_written(&self) -> (u64, u64, u64, u64) {
        self.chain_written
    }

    /// Of the last commit's space chain, how many rounds of taking its pages it took, and how many the first round
    /// took (`chain.rs`, `ROUNDS`).
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    #[must_use]
    pub fn chain_rounds(&self) -> (u64, u64) {
        self.chain_rounds
    }

    /// Keep no more than `keeps` branches in memory from now on and `keeps` pages that are not, for a check that
    /// wants what is kept to run short. What is kept now is forgotten.
    #[doc(hidden)]
    pub fn keep_pages(&mut self, keeps: usize) {
        self.kept = Kept::new(keeps);
    }

    /// The page store, for a check to say what the system refuses next.
    ///
    /// # Panics
    ///
    /// For a reader's tree, whose store readers share and is never written.
    pub fn store_mut(&mut self) -> &mut Store<F> {
        own(&mut self.store).expect("a check changes the store of a tree of its own")
    }

    /// Forget every page kept in memory and believe none, so that the next thing asked reads its pages from the
    /// file and holds each to its checksum, as a database just opened would. What a write has changed is the
    /// write's and is not forgotten. It is for a check: when a database can be opened again, this goes.
    pub fn forget(&mut self) {
        self.kept.clear();
        self.store.forget();
        self.found = (None, Vec::new());
    }

    /// Where the commit a read at `at` is of begins, or nothing if the commit has no tree. The open write has no
    /// root until it is committed: asked of it, this is the commit it began from.
    ///
    /// # Errors
    ///
    /// [`Error::NoWrite`] and [`Error::NoSuchHold`].
    pub fn root(&self, at: At) -> Result<Option<Root>, Error> {
        let commit = self.commit_at(at)?;
        Ok(commit.catalog.map(|under| Root { child: under.child, height: commit.height }))
    }

    /// Which pages are free and which wait to be, for a check to hold to what the file has.
    #[must_use]
    pub fn space(&self) -> &Space {
        &self.space
    }

    /// The subtrees a commit stopped using whole whose pages are not yet in the queue: the commit, the root of
    /// the subtree as its parent said it, and how many levels it has. Every page under one waits as the queue's
    /// pages do.
    pub fn dropped(&self) -> impl Iterator<Item = (u64, Child, u8)> + '_ {
        self.dropped.iter().copied()
    }

    /// How many pages the last walk went into, a page of a value or a long key among them: of [`Db::verify`], every
    /// page it read.
    #[must_use]
    pub fn pages_walked(&self) -> u64 {
        self.pages_walked
    }

    /// How many times a commit, once made, could not read a page of what was dropped and left it for the next:
    /// the one refusal a commit does not answer. Each time, the subtree is still among [`Db::dropped`].
    #[must_use]
    pub fn put_off(&self) -> u64 {
        self.put_off
    }

    /// The most rounds of taking pages a commit's chain has taken to find as many as its change needs, of the 64 it is
    /// given: a check holds the margin by it.
    #[must_use]
    pub fn rounds(&self) -> usize {
        self.rounds
    }

    /// The number of the newest commit.
    #[must_use]
    pub fn newest(&self) -> u64 {
        self.commits.len() as u64 - 1
    }

    /// Begin a write.
    ///
    /// # Errors
    ///
    /// [`Error::WriteOpen`] if one is open, and [`Error::Reading`] for a reader's tree.
    ///
    /// # Panics
    ///
    /// If a write was abandoned and no commit has been followed since ([`Db::is_abandoned`]).
    pub fn begin(&mut self) -> Result<(), Error> {
        self.begin_as(Seq::new(EPOCH, self.commits.len() as u32))
    }

    /// Begin a write that is to be committed as `seq`: the number the lock file says is next, where commits
    /// come from more than one process.
    ///
    /// # Errors
    ///
    /// [`Error::WriteOpen`] if one is open, and [`Error::Reading`] for a reader's tree.
    ///
    /// # Panics
    ///
    /// If a write was abandoned and no commit has been followed since ([`Db::is_abandoned`]).
    pub fn begin_as(&mut self, seq: Seq) -> Result<(), Error> {
        own(&mut self.store)?;
        if self.write.is_some() {
            return Err(Error::WriteOpen);
        }
        // What an abandoned write left of the space may have given out pages the newest commit reaches.
        assert!(!self.abandoned, "a commit is followed after a write is abandoned and before one is begun");
        self.noted_building.clear();
        // A write that begins has nothing in memory, whatever was brought into the one before it or its commit.
        (self.brought, self.weighed) = (0, Some(0));
        self.write = Some(Write {
            seq,
            trees: BTreeMap::new(),
            done: Vec::new(),
            marks: Vec::new(),
            spilled: Vec::new(),
            read: Vec::new(),
            passed: Vec::new(),
            taken: Vec::new(),
            latest: BTreeMap::new(),
            loaded: BTreeMap::new(),
            noted: BTreeMap::new(),
        });
        Ok(())
    }

    /// Begin a write that is only ever held in memory, as of commit `seq`: one a store that is read and not written
    /// may have, since it is never committed, and never spilled, however much it holds. It is how an open that
    /// writes nothing holds what the journal has past its checkpoint (`docs/design.md`, Read-only media), and it is
    /// read at [`At::Writing`]. What it is given is held to what the commit after it says by its content hash, and
    /// not written: one that would ask for a page of the file, a value staged or a spill, is refused as the store
    /// refuses a write ([`Error::Reading`]). Once it has what the journal holds it is a write no longer
    /// ([`Db::end_replay`]).
    ///
    /// # Errors
    ///
    /// [`Error::WriteOpen`] if a write is open, or one was replayed and is being read.
    pub fn begin_in_memory(&mut self, seq: Seq) -> Result<(), Error> {
        if self.written().is_some() {
            return Err(Error::WriteOpen);
        }
        self.bound = usize::MAX;
        self.noted_building.clear();
        self.write = Some(Write {
            seq,
            trees: BTreeMap::new(),
            done: Vec::new(),
            marks: Vec::new(),
            spilled: Vec::new(),
            read: Vec::new(),
            passed: Vec::new(),
            taken: Vec::new(),
            latest: BTreeMap::new(),
            loaded: BTreeMap::new(),
            noted: BTreeMap::new(),
        });
        Ok(())
    }

    /// Go on with the write held in memory as of the commit after it, `seq`: what it is given from here is that
    /// commit's.
    ///
    /// # Errors
    ///
    /// [`Error::NoWrite`] if no write is open.
    pub fn go_on_as(&mut self, seq: Seq) -> Result<(), Error> {
        let write = self.write.as_mut().ok_or(Error::NoWrite)?;
        write.seq = seq;
        Ok(())
    }

    /// Say that the write held in memory has all it is to have. It is no open write from here: it is read at
    /// [`At::Writing`] as it was, and whatever would change it, commit it or give it up finds no write open, as on a
    /// reader's tree. So every read is of the commit it was brought to (`open.writes-nothing`). What it did, which
    /// only a commit's record would say, is let go.
    ///
    /// # Errors
    ///
    /// [`Error::NoWrite`] if no write is open.
    pub fn end_replay(&mut self) -> Result<(), Error> {
        let write = self.write.take().ok_or(Error::NoWrite)?;
        self.replayed = Some(Write { done: Vec::new(), latest: BTreeMap::new(), noted: BTreeMap::new(), ..write });
        Ok(())
    }

    /// What a read at [`At::Writing`] is of: the write that is open, or the commit replayed into memory.
    fn written(&self) -> Option<&Write> {
        self.write.as_ref().or(self.replayed.as_ref())
    }

    /// The sequence number of a commit: what the write that is open is to be committed as, asked of it.
    ///
    /// # Errors
    ///
    /// [`Error::NoWrite`] and [`Error::NoSuchHold`].
    pub fn seq(&self, at: At) -> Result<Seq, Error> {
        match (at, self.written()) {
            (At::Writing, Some(write)) => Ok(write.seq),
            _ => Ok(self.commit_at(at)?.seq),
        }
    }

    /// Hold the newest commit, so that what it left can be read after later ones, and say the handle that holds
    /// it: one more than the last given, the first being 1.
    pub fn hold(&mut self) -> u64 {
        self.handles += 1;
        self.held.insert(self.handles, self.commits.len() - 1);
        self.handles
    }

    /// Let go of what a handle holds.
    ///
    /// # Errors
    ///
    /// [`Error::NoSuchHold`] if it holds nothing.
    pub fn let_go(&mut self, handle: u64) -> Result<(), Error> {
        self.held.remove(&handle).ok_or(Error::NoSuchHold)?;
        self.reclaim();
        Ok(())
    }

    /// Give out nothing of these extents, which are leased. What is past the end given out is brought before it, and free:
    /// whatever of it is not leased is given out as any free extent is, and what is leased is free once its lease ends.
    ///
    /// # Errors
    ///
    /// [`Error::WriteOpen`] if a write is open, and what growing the file refuses.
    pub fn hold_out(&mut self, leased: &[Extent]) -> Result<(), Error> {
        if self.write.is_some() {
            return Err(Error::WriteOpen);
        }
        let (end, to) = (self.store.end(), leased.iter().map(|(first, pages)| first + pages).max().unwrap_or(0));
        if to > end {
            own(&mut self.store)?.given_out(to)?;
            self.space.give((end, to - end));
        }
        self.space.hold_out(leased);
        Ok(())
    }

    /// Where an extent of `pages` pages may be leased: in the smallest free one that holds it, or past the end.
    #[must_use]
    pub fn leasable(&self, pages: u64) -> u64 {
        self.space.smallest(pages).unwrap_or(self.store.end())
    }

    /// Make free what no commit that is held can read.
    fn reclaim(&mut self) {
        self.reclaim_before(self.commits[self.commits.len() - 1].seq);
    }

    /// Make free what no commit that is held can read, `newest` being the newest commit that is published: not
    /// one being made, whose pages are not yet what anyone reads, and whose writer may die before they are.
    fn reclaim_before(&mut self, newest: Seq) {
        // Nothing is held that is newer than the newest commit, so the oldest held is the oldest there is.
        let held = self.held.values().map(|at| self.commits[*at].seq).min();
        let oldest = [held, self.floor, Some(newest)].into_iter().flatten().min().unwrap_or(newest);
        self.space.release(key(oldest));
        // What waits young waits for no checkpoint.
        let young = [held, self.young_floor, Some(newest)].into_iter().flatten().min().unwrap_or(newest);
        self.space.release_young(key(young));
    }

    /// How many pages wait to be given out again that no reader holds, `oldest` being the oldest commit a reader
    /// holds: what checkpoints alone are waited for. What waits young waits for no checkpoint, and is not counted.
    #[must_use]
    pub fn waiting(&self, oldest: Option<Seq>) -> u64 {
        let waiting = self.space.waiting(oldest.map(key));
        #[cfg(debug_assertions)]
        assert_eq!(
            waiting,
            self.space
                .queued()
                .filter(|(commit, _)| *commit & crate::space::YOUNG == 0
                    && oldest.is_none_or(|oldest| *commit <= key(oldest)))
                .map(|(_, (_, pages))| pages)
                .sum(),
            "what is kept of what waits is what counting finds"
        );
        waiting
    }

    /// Hold back, from outside this process, every commit from `floor` on: what it reads is not freed. The
    /// checkpoint before the newest, which a recovery may start from, is held so. None holds nothing back.
    pub fn hold_back(&mut self, floor: Option<Seq>) {
        self.floor = floor;
    }

    /// Say after which commit a page is born in no checkpoint's tree, none for no page, and the oldest commit another
    /// process's reader holds, none for none: a page born after `after` that a commit stops using waits for that, the
    /// roots kept and the newest commit alone (young pages).
    pub fn hold_young(&mut self, after: Option<Seq>, readers: Option<Seq>) {
        self.young_after = after;
        self.young_floor = readers;
    }

    /// Give up the write that is open, and everything it did.
    ///
    /// # Errors
    ///
    /// [`Error::NoWrite`] if none is open.
    pub fn abort(&mut self) -> Result<(), Error> {
        let write = self.write.take().ok_or(Error::NoWrite)?;
        // What it spilled and took for its record to name is its own, and nothing else knows of it.
        write.spilled.iter().for_each(|page| self.space.give((*page, 1)));
        write.taken.iter().for_each(|extent| self.space.give(*extent));
        Ok(())
    }

    /// Let go of the write that is open, if one is, wherever in it whoever made it stopped: a panic, the caller's
    /// or the kernel's own, may have left the space half changed, so nothing of it is put back. The next commit
    /// followed is followed whatever its number, and the space is loaded from what it says
    /// ([`Db::is_abandoned`]).
    pub fn abandon(&mut self) {
        // A commit stopped between its mark and its keep leaves the mark. It is let go and nothing is put back by it:
        // the space is loaded again, whole, from what the commit followed next says, before anything is begun.
        self.space.keep();
        self.write = None;
        self.abandoned = true;
    }

    /// Whether a write was abandoned and no commit has been followed since: nothing is built on the space as it is.
    #[must_use]
    pub fn is_abandoned(&self) -> bool {
        self.abandoned
    }

    /// Have a write spill what it has in memory once it has more than `bound` pages' worth there.
    pub fn set_bound(&mut self, bound: usize) {
        self.bound = bound;
    }

    /// Join what a write leaves small as it was joined before a join the write would cut back where it was came to
    /// be left alone: read, joined and written again. The old rule, kept for a check to measure what the new one
    /// writes and how large it leaves a tree against it.
    #[doc(hidden)]
    pub fn join_as_before(&mut self) {
        self.join_as_before = true;
    }

    /// How many joins by the old rule wrote back the two pages they read, in a build with checks: what the new rule
    /// asserts never happens, counted where it does.
    #[doc(hidden)]
    pub fn joins_cut_back(&self) -> u64 {
        self.joins_cut_back
    }

    /// How many pages beside a small node writes have read to weigh a join: what is left of a join the write would
    /// cut back, which is left alone and still read.
    #[doc(hidden)]
    pub fn neighbours_read(&self) -> u64 {
        self.neighbours_read
    }

    /// How many nodes joins made of more than two, in a build with checks.
    #[doc(hidden)]
    pub fn joins_of_more(&self) -> u64 {
        self.joins_of_more
    }

    /// How many places where what joins made met were taken away by settling what a join of branches put side by
    /// side, its two sides joined, in a build with checks.
    #[doc(hidden)]
    pub fn met_settled_away(&self) -> u64 {
        self.met_settled_away
    }

    /// The pages the write that is open has spilled, which are its own: none outside one. For a check to account
    /// for them.
    #[must_use]
    pub fn spilled_pages(&self) -> &[u64] {
        self.write.as_ref().map_or(&[], |write| &write.spilled)
    }

    /// The extents the write that is open took for what its record is to name, trees built aside inside it
    /// ([`Db::load_inside`]) and values too long for a record ([`Db::put`]): its own, as what it spilled is. None
    /// outside one.
    #[must_use]
    pub fn taken(&self) -> &[Extent] {
        self.write.as_ref().map_or(&[], |write| &write.taken)
    }

    /// Take `pages` pages one after another for the write that is open, as its own, for its record to name: from the
    /// lowest free extent that holds them, or the end of the file.
    fn take_own(&mut self, pages: u64) -> Result<u64, Error> {
        if self.write.is_none() {
            return Err(Error::NoWrite);
        }
        let first = match self.space.take_lowest(pages) {
            Some(first) => first,
            None => own(&mut self.store)?.take(pages)?.get(),
        };
        self.write.as_mut().expect("it is open").taken.push((first, pages));
        Ok(first)
    }

    /// Write a value too long for a record into pages of the write's own, sync them and read them back: what it is
    /// linked as, so that its record names where it lies and holds none of it.
    fn staged(&mut self, value: &[u8]) -> Result<Spill, Error> {
        let (size, len) = (self.store.page_size() as u64, value.len() as u64);
        let page = PageNumber::new(self.take_own(len.div_ceil(size))?).ok_or(FULL)?;
        own(&mut self.store)?.write_spilled(page, value)?;
        if let Err(refused) = own(&mut self.store)?.sync() {
            self.sync_failed = true;
            return Err(refused.into());
        }
        let spill = Spill { len, page, hash: Blake3::of(value), head: false };
        // Its last page was written whole, zeros past it, so the hash of what is read back holds all of it.
        self.spilled(&spill)?;
        Ok(spill)
    }

    /// Whether a sync of what a load inside a write filled failed since this was last asked: the session's to end, as
    /// any failed sync of the data file ends it, since the system may have marked pages clean that it did not write.
    pub fn sync_failed(&mut self) -> bool {
        core::mem::take(&mut self.sync_failed)
    }

    fn commit_at(&self, at: At) -> Result<Commit, Error> {
        let newest = self.commits[self.commits.len() - 1];
        match at {
            At::Writing if self.written().is_some() => Ok(newest),
            At::Writing => Err(Error::NoWrite),
            At::Newest => Ok(newest),
            At::Held(handle) => self.held.get(&handle).map(|at| self.commits[*at]).ok_or(Error::NoSuchHold),
        }
    }

    /// Bytes that lie in pages of their own, held to their hash.
    fn spilled(&mut self, spill: &Spill) -> Result<Bytes, Error> {
        let len = usize::try_from(spill.len).map_err(|_| Malformed::OverLimit)?;
        // A length is what a page says, and memory is not taken on a page's word: the bytes are in the file or
        // they are not.
        let mut bytes;
        if spill.head {
            let (runs, _) = self.lying(spill)?;
            bytes = vec![0; len];
            self.read_runs(&runs, &mut bytes)?;
        } else {
            // One run, which its cell names: nothing is asked for but the bytes (as [`Db::lying`] says where it lies).
            let size = self.store.page_size() as u64;
            self.store.holds(spill.page, spill.len)?;
            bytes = vec![0; len];
            self.read_runs(&[Run { page: spill.page, pages: spill.len.div_ceil(size) }], &mut bytes)?;
        }
        if Blake3::of(&bytes) == spill.hash { Ok(bytes) } else { Err(Error::NotTheTree(Malformed::Reserved)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Fault;

    #[test]
    fn the_live_prefix_stops_at_the_first_page_not_kept() {
        let first = 37;
        for pages in [0, 1, 2, 7, 8, 9] {
            for kept in 0..=pages {
                let mut live: BTreeSet<_> = (first..first + kept).collect();
                live.extend([first - 1, first + pages]);
                assert_eq!(super::kept_of(&live, first, pages), kept, "{kept} of {pages}");
            }
        }
    }

    #[test]
    fn an_empty_user_tree_beside_epochs_counts_even_when_its_hash_is_zero() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        db.create_tree(EPOCHS, Layout::default()).expect("the history");
        db.commit().expect("it is committed");
        let (before, present) = db.content_and_user_trees(At::Newest).expect("the history alone");
        assert!(!present);
        db.begin().expect("it begins");
        db.create_tree(b"empty", Layout::default()).expect("an empty tree sorts after the history");
        db.commit().expect("it is committed");
        assert_eq!(db.content_and_user_trees(At::Newest), Ok((before, true)));
        assert_eq!(db.has_user_trees(), Ok(true));
    }

    #[test]
    fn one_cursor_is_read_by_name_at_the_requested_snapshot() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        let seq = Seq::new(2, 7);
        db.begin().expect("it begins");
        db.put(CURSORS, b"feed", &seq.to_bytes()).expect("a cursor");
        assert_eq!(db.cursor(At::Writing, b"feed"), Ok(Some(seq)));
        assert_eq!(db.cursor(At::Newest, b"feed"), Ok(None));
        db.commit().expect("it is committed");
        assert_eq!(db.cursor(At::Newest, b"feed"), Ok(Some(seq)));
        assert_eq!(db.cursor(At::Newest, b"other"), Ok(None));
    }

    /// A file in memory.
    #[derive(Default)]
    pub(super) struct Memory(Vec<u8>);

    impl File for Memory {
        fn len(&self) -> u64 {
            self.0.len() as u64
        }

        fn copy_out(&self, at: u64, into: &mut [u8]) -> Result<(), Fault> {
            if let Some(fault) = Fault::past_the_end(at, into.len(), self.len()) {
                return Err(fault);
            }
            into.copy_from_slice(&self.0[at as usize..at as usize + into.len()]);
            Ok(())
        }

        fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), Fault> {
            if let Some(fault) = Fault::past_the_end(at, bytes.len(), self.len()) {
                return Err(fault);
            }
            self.0[at as usize..at as usize + bytes.len()].copy_from_slice(bytes);
            Ok(())
        }

        fn grow(&mut self, len: u64) -> Result<(), Fault> {
            self.0.resize(self.0.len().max(len as usize), 0);
            Ok(())
        }

        fn sync(&mut self) -> Result<(), Fault> {
            Ok(())
        }
    }

    /// A file in memory that, once told to, keeps every write of more than a page with one byte of it changed.
    struct Garbling {
        file: Memory,
        armed: alloc::rc::Rc<core::cell::Cell<bool>>,
    }

    impl File for Garbling {
        fn len(&self) -> u64 {
            self.file.len()
        }

        fn copy_out(&self, at: u64, into: &mut [u8]) -> Result<(), Fault> {
            self.file.copy_out(at, into)
        }

        fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), Fault> {
            let mut kept = bytes.to_vec();
            if self.armed.get() && kept.len() > 4096 {
                kept[100] ^= 1;
            }
            self.file.write(at, &kept)
        }

        fn grow(&mut self, len: u64) -> Result<(), Fault> {
            self.file.grow(len)
        }

        fn sync(&mut self) -> Result<(), Fault> {
            self.file.sync()
        }
    }

    /// A separator is printed as its bytes are, whether it has them or shares the page they lie in: what a check that
    /// fails on an entry says of it.
    #[test]
    fn a_separator_is_printed_as_its_bytes() {
        assert_eq!(alloc::format!("{:?}", Sep::from(&b"row"[..])), alloc::format!("{:?}", &b"row"[..]));
    }

    /// What a range misses of the keys from one separator up to the next, told from asking of every key there is.
    #[test]
    fn a_range_misses_what_lies_between_two_separators_only_where_it_has_no_key_there() {
        let keys: Vec<Vec<u8>> = (0..8u8).map(|n| vec![n]).collect();
        let ends = || {
            let bounds = [1u8, 3, 4, 6].into_iter().flat_map(|n| [Bound::Included(vec![n]), Bound::Excluded(vec![n])]);
            bounds.chain([Bound::Unbounded])
        };
        for range in ends().flat_map(|from| ends().map(move |to| (from.clone(), to))) {
            for (low, high) in [(0, Some(3)), (1, Some(4)), (3, Some(4)), (3, Some(6)), (4, None), (6, None), (7, None)]
            {
                let has = |key: &&Vec<u8>| {
                    key[0] >= low && high.is_none_or(|high| key[0] < high) && RangeBounds::contains(&range, *key)
                };
                let has_one = keys.iter().any(|key| has(&key));
                let missed = misses(&range, &[low], high.map(|high| [high]).as_ref().map(<[u8; 1]>::as_slice));
                // It may go down into what has none, as where the range has no key at all, and never pass one by.
                assert!(!(missed && has_one), "{range:?} has a key from {low} up to {high:?}");
                let past = |bound: &Bound<Vec<u8>>, beyond: &dyn Fn(u8) -> bool| match bound {
                    Bound::Included(end) | Bound::Excluded(end) => beyond(end[0]),
                    Bound::Unbounded => false,
                };
                if past(&range.1, &|end| low > end) || past(&range.0, &|start| high.is_some_and(|high| high <= start)) {
                    assert!(missed, "{range:?} ends before {low} or begins at {high:?} or after");
                }
            }
        }
    }

    /// A value too long for a record is read back once it is synced: one the file did not keep as it was written is
    /// refused, and nothing of it is linked.
    #[test]
    fn a_long_value_the_file_did_not_keep_is_refused() {
        let armed = alloc::rc::Rc::new(core::cell::Cell::new(false));
        let file = Garbling { file: Memory::default(), armed: alloc::rc::Rc::clone(&armed) };
        let mut db = Db::create(file, 4096, *b"a database's own").expect("it is made");
        db.begin().expect("no write is open");
        db.put(b"t", b"short", b"v").expect("it is put");
        armed.set(true);
        assert_eq!(db.put(b"t", b"long", &vec![7; 2 << 20]), Err(Error::NotTheTree(Malformed::Reserved)));
        assert_eq!(db.get(At::Writing, b"t", b"long"), Ok(None));
    }

    /// A value too long for a record, put with no write open, is refused, and takes no page: the file does not grow.
    #[test]
    fn a_long_value_put_with_no_write_open_is_refused() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        let end = db.store.end();
        assert_eq!(db.put(b"t", b"long", &vec![7; 2 << 20]), Err(Error::NoWrite));
        assert_eq!(db.store.end(), end);
    }

    /// Bytes appended a record's worth at a time leave no mark of their own: the next mark is numbered as if none were
    /// set.
    #[test]
    fn bytes_appended_a_record_s_worth_at_a_time_leave_no_mark() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("no write is open");
        assert_eq!(db.append(b"t", b"k", &vec![7; 3 << 20]), Ok(false));
        assert_eq!(db.savepoint(), Ok(1));
    }

    /// Bytes appended under a key no record holds with nothing beside it are appended whole, as under any key.
    #[test]
    fn bytes_appended_under_a_key_no_record_holds_are_appended() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("no write is open");
        let key = vec![1; Record::OPS];
        assert_eq!(db.append(b"t", &key, b"bytes"), Ok(false));
        assert_eq!(db.get(At::Writing, b"t", &key), Ok(Some(b"bytes".to_vec())));
    }

    /// The entries of a root that is a branch, read from the file, and the level under it.
    fn entries_of<F: File>(db: &mut Db<F>, root: &Child, height: u8) -> (Vec<(Sep, Node)>, u8) {
        let Node::Branch(entries, _) = db.load(root, height).expect("it is read") else { panic!("it is a branch") };
        (entries.to_vec(), height - 1)
    }

    /// The entries of the root of the newest commit's tree `t`, and the level under it.
    fn root_entries(db: &mut Db<Memory>) -> (Vec<(Sep, Node)>, u8) {
        let newest = db.commits[db.commits.len() - 1];
        let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
        let Some(Node::Page(root)) = tree.root else { panic!("a tree committed is a page") };
        entries_of(db, &root.child, tree.height)
    }

    /// The entries of the root of the newest commit's catalog, and the level under it.
    fn catalog_entries(db: &mut Db<Memory>) -> (Vec<(Sep, Node)>, u8) {
        let newest = db.commits[db.commits.len() - 1];
        let root = newest.catalog.expect("there is a catalog");
        entries_of(db, &root.child, newest.height)
    }

    /// Whether the first child of a root's entries, a branch, has for its first separator the one its parent holds.
    fn fenced(db: &mut Db<Memory>, (entries, level): (Vec<(Sep, Node)>, u8)) -> bool {
        let Node::Page(first) = &entries[0].1 else { panic!("a branch read has pages under it") };
        let (under, _) = entries_of(db, &first.child, level);
        under[0].0 == entries[0].0
    }

    /// A tree of three levels or more, of keys 0 to 2000, and the separator of its root's second entry.
    ///
    /// The tests built on a tree this size, or on the taller ones below, are not run under Miri, each of them one to
    /// several hours there. What Miri looks at is unsafe code, and the kernel and the format hold none: under these
    /// tests it is the standard library's, under the same calls the tests of smaller trees make.
    fn three_levels() -> (Db<Memory>, Bytes) {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for key in 0..2000_u32 {
            db.put(b"t", &key.to_be_bytes(), &[7; 1000]).expect("it is put");
        }
        db.commit().expect("it is committed");
        let (entries, level) = root_entries(&mut db);
        assert!(level >= 2 && entries.len() > 2, "a tree of three levels or more");
        (db, entries[1].0.to_vec())
    }

    /// Delete, a key at a time, every key of `t` before `second`: all that is under its root's first entry.
    fn delete_the_first(db: &mut Db<Memory>, second: &[u8]) {
        for key in (0..2000_u32).map(u32::to_be_bytes).take_while(|key| key[..] < *second) {
            assert_eq!(db.delete(b"t", &key), Ok(true));
        }
    }

    /// A range delete that cuts out a branch whole, beside a branch the same write changed and so has in memory: the
    /// one beside it comes to cover the keys cut, and its last child, kept as it lies, covers them now. The keys cut
    /// have changed, though neither page says so.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_cut_out_beside_one_in_memory_has_changed_its_keys() {
        let (mut db, second) = three_levels();
        let (entries, _) = root_entries(&mut db);
        assert!(entries.len() > 3, "a root of four entries or more");
        let third = entries[2].0.to_vec();
        let since = db.commits[db.commits.len() - 1].seq;
        db.begin().expect("it begins");
        db.put(b"t", &0_u32.to_be_bytes(), &[9; 1000]).expect("it is put");
        let cut = (Bound::Included(second.clone()), Bound::Excluded(third.clone()));
        assert!(db.delete_range(b"t", &cut).expect("it is deleted") > 0);
        db.commit().expect("it is committed");
        for key in (0..2000_u32).map(u32::to_be_bytes).filter(|key| key[..] >= second[..] && key[..] < third[..]) {
            let one = (Bound::Included(key.to_vec()), Bound::Included(key.to_vec()));
            assert_eq!(db.changed_since(At::Newest, b"t", &one, since), Ok(true), "{key:?}");
        }
    }

    /// A branch that took the keys of one cut out beside it, its interval moving and its last child kept as it lies,
    /// then made small and joined as one page into the branch before it: the page covers what both covered, and the
    /// keys cut have changed, which the interval of the branch joined into does not say.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_that_took_a_neighbour_s_keys_joined_as_one_page_has_changed_them() {
        let (mut db, _) = three_levels();
        let (entries, _) = root_entries(&mut db);
        assert!(entries.len() > 3, "a root of four entries or more");
        let at = |nth: usize| u32::from_be_bytes(entries[nth].0[..].try_into().expect("a key is four bytes"));
        let (second, third, fourth) = (at(1), at(2), at(3));
        let range = |from: u32, to: u32| {
            (Bound::Included(from.to_be_bytes().to_vec()), Bound::Excluded(to.to_be_bytes().to_vec()))
        };
        let since = db.commits[db.commits.len() - 1].seq;
        // The third entry cut out whole: the second takes its keys.
        db.begin().expect("it begins");
        assert!(db.delete_range(b"t", &range(third, fourth)).expect("it is deleted") > 0);
        db.commit().expect("it is committed");
        // The first two made small, the second's last leaves kept as they lie: joined, as one page.
        db.begin().expect("it begins");
        assert!(db.delete_range(b"t", &range(60, second - 60)).expect("it is deleted") > 0);
        assert!(db.delete_range(b"t", &range(second + 60, third - 60)).expect("it is deleted") > 0);
        db.commit().expect("it is committed");
        let (now, _) = root_entries(&mut db);
        assert_eq!(now[1].0[..], fourth.to_be_bytes(), "the first two are one page, which covers what the third did");
        for key in third..fourth {
            let one = (Bound::Included(key.to_be_bytes().to_vec()), Bound::Included(key.to_be_bytes().to_vec()));
            assert_eq!(db.changed_since(At::Newest, b"t", &one, since), Ok(true), "{key}");
        }
    }

    /// What a node joined of `parts` is written as, as `kept` gives it: a page for each of `cuts`, each beginning at
    /// its key, with the commit's interval, 9.
    fn kept_of(parts: &[(&[u8], Option<u32>)], cuts: &[&[u8]]) -> Vec<u32> {
        let child = |page| Child {
            page: PageNumber::new(page).expect("not zero"),
            checksum: 0,
            stamp: Seq::new(1, 9),
            interval: Seq::new(1, 9),
            count: 1,
            hash: [0; 16],
        };
        let written = (1..)
            .zip(cuts)
            .map(|(page, begins)| (Bytes::from(*begins), Under { child: child(page), summary: [0; catalog::SUMMARY] }));
        let parts = parts.iter().map(|(begins, interval)| (Bytes::from(*begins), interval.map(|at| Seq::new(1, at))));
        let read = Read { pages: Vec::new(), interval: None, parts: parts.collect(), was: None };
        let mut written: Vec<(Bytes, Under)> = written.collect();
        Db::<Memory>::kept(&mut written, &read);
        written.iter().map(|(_, under)| under.child.interval.place()).collect()
    }

    /// A node others were joined to, written as pages: each takes the newest interval of the parts whose keys it
    /// covers, over exactly one's that one's, and the commit's where one of them came to cover keys another covered
    /// and has none.
    #[test]
    fn a_join_written_again_takes_the_newest_interval_of_the_parts_each_page_covers() {
        let two = [(&b""[..], Some(3)), (b"m", Some(5))];
        assert_eq!(kept_of(&two, &[b""]), [5], "as one page");
        assert_eq!(kept_of(&two, &[b"", b"m"]), [3, 5], "cut where they met");
        assert_eq!(kept_of(&two, &[b"", b"f"]), [3, 5], "cut before");
        assert_eq!(kept_of(&two, &[b"", b"t"]), [5, 5], "cut after");
        assert_eq!(kept_of(&[(b"", Some(5)), (b"m", Some(3))], &[b"", b"t"]), [5, 3], "the newer first, cut after");
        assert_eq!(kept_of(&[(b"", Some(3)), (b"m", None)], &[b"", b"m"]), [3, 9], "one with none, where they met");
        assert_eq!(kept_of(&[(b"", Some(3)), (b"m", None)], &[b""]), [9], "one with none, as one page");
        let three = [(&b""[..], Some(3)), (b"h", Some(5)), (b"p", Some(7))];
        assert_eq!(kept_of(&three, &[b"", b"h", b"p"]), [3, 5, 7], "where each met");
        assert_eq!(kept_of(&three, &[b"", b"p"]), [5, 7], "the first two together");
        assert_eq!(kept_of(&three, &[b"", b"h"]), [3, 7], "the last two together");
        assert_eq!(kept_of(&three, &[b"", b"d", b"p"]), [3, 5, 7], "the first two cut elsewhere");
        assert_eq!(kept_of(&three, &[b"", b"h", b"k"]), [3, 5, 7], "the last two cut elsewhere");
        let between = [(&b""[..], Some(3)), (b"h", None), (b"p", Some(7))];
        assert_eq!(kept_of(&between, &[b"", b"d", b"q"]), [3, 9, 7], "one with none between");
    }

    /// A file in memory that, once told to, refuses every write and every growth.
    struct Refusing {
        file: Memory,
        armed: Rc<core::cell::Cell<bool>>,
    }

    impl File for Refusing {
        fn len(&self) -> u64 {
            self.file.len()
        }

        fn copy_out(&self, at: u64, into: &mut [u8]) -> Result<(), Fault> {
            self.file.copy_out(at, into)
        }

        fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), Fault> {
            if self.armed.get() {
                return Err(Fault::Io(5));
            }
            self.file.write(at, bytes)
        }

        fn grow(&mut self, len: u64) -> Result<(), Fault> {
            if self.armed.get() {
                return Err(Fault::Io(5));
            }
            self.file.grow(len)
        }

        fn sync(&mut self) -> Result<(), Fault> {
            self.file.sync()
        }
    }

    /// A commit refused after it joined, the write going on: the first two of the root's entries made small and
    /// joined, then the third cut out whole beside them, and committed. The joined node comes to cover the keys cut,
    /// under its last child as it lies, and is written again cut where the two met: the keys cut have changed, though
    /// the interval the second had says not, and the first's keys, which the cut did not reach, have not.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_join_a_refused_commit_left_has_changed_the_keys_of_one_cut_out_beside_it() {
        let armed = Rc::new(core::cell::Cell::new(false));
        let file = Refusing { file: Memory::default(), armed: armed.clone() };
        let mut db = Db::create(file, 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for key in 0..2000_u32 {
            db.put(b"t", &key.to_be_bytes(), &[7; 1000]).expect("it is put");
        }
        db.commit().expect("it is committed");
        let newest = db.commits[db.commits.len() - 1];
        let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
        let Some(Node::Page(root)) = tree.root else { panic!("a tree committed is a page") };
        let (entries, _) = entries_of(&mut db, &root.child, tree.height);
        let at = |nth: usize| u32::from_be_bytes(entries[nth].0[..].try_into().expect("a key is four bytes"));
        let (second, third, fourth) = (at(1), at(2), at(3));
        // Where the two are cut where they met depends on what is left of each, found by a search over both: a
        // tree of another shape is another case.
        assert_eq!((second, third, fourth), (276, 560, 844), "the shape the case was found in");
        let range = |from: u32, to: u32| {
            (Bound::Included(from.to_be_bytes().to_vec()), Bound::Excluded(to.to_be_bytes().to_vec()))
        };
        db.begin().expect("it begins");
        assert!(db.delete_range(b"t", &range(141, second)).expect("it is deleted") > 0);
        assert!(db.delete_range(b"t", &range(second, second + 144)).expect("it is deleted") > 0);
        armed.set(true);
        assert!(db.commit().is_err(), "the commit is refused, after it joined");
        armed.set(false);
        assert!(db.delete_range(b"t", &range(third, fourth)).expect("it is deleted") > 0);
        db.commit().expect("it is committed");
        for key in third..fourth {
            let one = (Bound::Included(key.to_be_bytes().to_vec()), Bound::Included(key.to_be_bytes().to_vec()));
            assert_eq!(db.changed_since(At::Newest, b"t", &one, newest.seq), Ok(true), "{key}");
        }
        // Only the part they came to has its interval cleared: the first part, which the cut did not reach, keeps its
        // own, and most of its keys are answered unchanged once it is written again as a page of its own. Clearing
        // every part's answers them changed; clearing none, or the other part's, answers the cut keys unchanged.
        let mut kept = |key: u32| {
            let one = (Bound::Included(key.to_be_bytes().to_vec()), Bound::Included(key.to_be_bytes().to_vec()));
            db.changed_since(At::Newest, b"t", &one, newest.seq)
        };
        let unchanged = (0..141).filter(|key| kept(*key) == Ok(false)).count();
        assert!(unchanged > 100, "{unchanged} of 141 kept their interval");
    }

    /// A commit refused after it joined, the write going on: the root's third entry made small and joined into the
    /// second, the second's part then made small too, and the first entry cut out whole before them, and committed.
    /// The joined node comes to cover the keys cut, under its first part, and is written again cut where the two met:
    /// the keys cut have changed, and the third's keys, which the cut did not reach, have not.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_join_a_refused_commit_left_has_changed_the_keys_of_the_first_entry_cut_out_before_it() {
        let armed = Rc::new(core::cell::Cell::new(false));
        let file = Refusing { file: Memory::default(), armed: armed.clone() };
        let mut db = Db::create(file, 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for key in 0..2000_u32 {
            db.put(b"t", &key.to_be_bytes(), &[7; 1000]).expect("it is put");
        }
        db.commit().expect("it is committed");
        let newest = db.commits[db.commits.len() - 1];
        let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
        let Some(Node::Page(root)) = tree.root else { panic!("a tree committed is a page") };
        let (entries, _) = entries_of(&mut db, &root.child, tree.height);
        let at = |nth: usize| u32::from_be_bytes(entries[nth].0[..].try_into().expect("a key is four bytes"));
        let (second, third, fourth) = (at(1), at(2), at(3));
        // The third is joined into the second only if the second is not small when the commit is refused, and they
        // are cut where they met only for what is left of each, found by a search over both: a tree of another shape
        // is another case.
        assert_eq!((second, third, fourth), (276, 560, 844), "the shape the case was found in");
        let range = |from: u32, to: u32| {
            (Bound::Included(from.to_be_bytes().to_vec()), Bound::Excluded(to.to_be_bytes().to_vec()))
        };
        db.begin().expect("it begins");
        assert!(db.delete_range(b"t", &range(third + 140, fourth)).expect("it is deleted") > 0);
        armed.set(true);
        assert!(db.commit().is_err(), "the commit is refused, after it joined");
        armed.set(false);
        assert!(db.delete_range(b"t", &range(second + 144, third)).expect("it is deleted") > 0);
        let first = (Bound::Unbounded, Bound::Excluded(second.to_be_bytes().to_vec()));
        assert!(db.delete_range(b"t", &first).expect("it is deleted") > 0);
        db.commit().expect("it is committed");
        let mut changed = |key: u32| {
            let one = (Bound::Included(key.to_be_bytes().to_vec()), Bound::Included(key.to_be_bytes().to_vec()));
            db.changed_since(At::Newest, b"t", &one, newest.seq)
        };
        for key in 0..second {
            assert_eq!(changed(key), Ok(true), "{key}");
        }
        // Only the part they came to has its interval cleared: the third's, which the cut did not reach, keeps its
        // own, and most of its keys are answered unchanged once it is written again as a page of its own. Clearing
        // the other part's answers them changed.
        let unchanged = (third..third + 140).filter(|key| changed(*key) == Ok(false)).count();
        assert!(unchanged > 100, "{unchanged} of 140 kept their interval");
    }

    /// How many keys of `three_levels` lie under its root's first entry, before `second`.
    fn under_first(second: &[u8]) -> u32 {
        (0..2000_u32).take_while(|key| key.to_be_bytes()[..] < *second).count() as u32
    }

    /// The keys under the root's first entry that `changed_since` says have changed since `since`, each asked alone.
    fn said_changed(db: &mut Db<Memory>, second: &[u8], since: Seq) -> Vec<u32> {
        (0..under_first(second))
            .filter(|key| {
                let key = key.to_be_bytes().to_vec();
                let one = (Bound::Included(key.clone()), Bound::Included(key));
                db.changed_since(At::Newest, b"t", &one, since).expect("it answers")
            })
            .collect()
    }

    /// A leaf of `three_levels` holds four rows, and the root's first entry covers hundreds.
    const TWO_LEAVES: usize = 8;

    /// A key put again writes its leaf, the branch over it and the root, and moves no entry's keys: no more than its
    /// leaf is said changed of all its root's entry covers, as every key there would be if an entry's interval moved
    /// whenever its page was written.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_key_put_again_changes_its_leaf_and_not_the_rest_of_its_entry() {
        let (mut db, second) = three_levels();
        let mid = under_first(&second) / 2;
        let since = db.commits[db.commits.len() - 1].seq;
        db.begin().expect("it begins");
        db.put(b"t", &mid.to_be_bytes(), &[9; 1000]).expect("it is put");
        db.commit().expect("it is committed");
        let said = said_changed(&mut db, &second, since);
        assert!(said.contains(&mid) && said.len() <= TWO_LEAVES, "{said:?}");
    }

    /// A leaf that splits moves the keys of its entry and of the one it makes: no more than its halves are said
    /// changed. Leaves beside it are emptied first, so that the branch over it has room and does not split too.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_leaf_that_splits_changes_its_halves_and_not_the_rest_of_its_entry() {
        let (mut db, second) = three_levels();
        let mid = under_first(&second) / 2;
        assert!(mid + 40 < under_first(&second), "room under the root's first entry");
        db.begin().expect("it begins");
        (mid + 16..mid + 40).for_each(|key| assert_eq!(db.delete(b"t", &key.to_be_bytes()), Ok(true)));
        db.commit().expect("it is committed");
        let since = db.commits[db.commits.len() - 1].seq;
        db.begin().expect("it begins");
        for more in 0..4_u8 {
            db.put(b"t", &[&mid.to_be_bytes()[..], &[more]].concat(), &[9; 1000]).expect("it is put");
        }
        db.commit().expect("it is committed");
        let said = said_changed(&mut db, &second, since);
        assert!(said.contains(&mid) && said.len() <= TWO_LEAVES, "{said:?}");
    }

    /// A range delete that cuts whole leaves out moves the keys of the leaf that comes to cover theirs: what it
    /// deleted, the leaves at its two ends, and a leaf beside each that one left small is joined to, are said changed,
    /// and nothing else under that entry of the root.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_range_delete_changes_its_range_and_the_leaves_at_its_ends() {
        let (mut db, second) = three_levels();
        let (from, to) = (under_first(&second) / 4, under_first(&second) / 2);
        let since = db.commits[db.commits.len() - 1].seq;
        db.begin().expect("it begins");
        let range = (Bound::Included(from.to_be_bytes().to_vec()), Bound::Excluded(to.to_be_bytes().to_vec()));
        assert_eq!(db.delete_range(b"t", &range), Ok(u64::from(to - from)));
        db.commit().expect("it is committed");
        let said = said_changed(&mut db, &second, since);
        assert!((from..to).all(|key| said.contains(&key)), "{said:?}");
        let ends = TWO_LEAVES as u32;
        assert!(said.iter().all(|key| (from - ends..to + ends).contains(key)), "{from}..{to}: {said:?}");
    }

    /// A branch whose first child comes to hold nothing, and whose next child is a branch it keeps as a page: that one is
    /// written again with the branch's fence for its first separator, which is what a branch's first separator is.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_that_comes_first_once_those_before_it_hold_nothing_holds_its_parent_s_fence() {
        let (mut db, second) = three_levels();
        db.begin().expect("it begins");
        delete_the_first(&mut db, &second);
        db.commit().expect("it is committed");
        let root = root_entries(&mut db);
        assert!(fenced(&mut db, root));
    }

    /// A root left one child that holds anything gives way to it: one that was not first, and is a branch of more than
    /// one, is written again with the root's fence, which is of no bytes.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_a_root_gives_way_to_holds_the_root_s_fence() {
        let (mut db, _) = three_levels();
        let (entries, level) = root_entries(&mut db);
        let last = entries.last().expect("it has entries").0.clone();
        db.begin().expect("it begins");
        for key in (0..2000_u32).map(u32::to_be_bytes).take_while(|key| key[..] < last[..]) {
            assert_eq!(db.delete(b"t", &key), Ok(true));
        }
        db.commit().expect("it is committed");
        let (entries, under) = root_entries(&mut db);
        assert_eq!(under, level - 1, "the root gave way");
        assert!(entries[0].0.is_empty(), "its first separator is the root's fence");
    }

    /// And to its own in turn while it is a branch of one: the first branch of more than one is the root, and holds
    /// the root's fence, though it was kept as a page under a branch of one, itself kept as a page.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_a_root_gives_way_to_through_a_branch_of_one_holds_the_root_s_fence() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for key in 0..30_000_u32 {
            db.put(b"t", &key.to_be_bytes(), &[7; 1000]).expect("it is put");
        }
        db.commit().expect("it is committed");
        let (entries, level) = root_entries(&mut db);
        assert!(level >= 3 && entries.len() > 1, "a tree of four levels or more");
        let (separator, last) = entries.last().expect("it has entries").clone();
        let Node::Page(last) = last else { panic!("a branch read has pages under it") };
        let (under, _) = entries_of(&mut db, &last.child, level);
        assert!(under.len() > 1, "the last branch has more than one");
        let from = under.last().expect("it has entries").0.clone();
        let delete = |db: &mut Db<Memory>, from: &[u8], to: &[u8]| {
            db.begin().expect("it begins");
            let keys = (0..30_000_u32).map(u32::to_be_bytes).filter(|key| key[..] >= *from && key[..] < *to);
            keys.for_each(|key| assert_eq!(db.delete(b"t", &key), Ok(true)));
            db.commit().expect("it is committed");
        };
        // The last branch left one, which is committed so, and then all before it.
        delete(&mut db, &separator, &from);
        delete(&mut db, &[], &separator);
        let (entries, under) = root_entries(&mut db);
        assert_eq!(under, level - 2, "the root gave way twice");
        assert!(entries.len() > 1 && entries[0].0.is_empty(), "its first separator is the root's fence");
    }

    /// The same a level further down, under a branch in memory: a tree of four levels whose first branch's first
    /// branch comes to hold nothing.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_further_down_that_comes_first_holds_its_parent_s_fence() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for key in 0..30_000_u32 {
            db.put(b"t", &key.to_be_bytes(), &[7; 1000]).expect("it is put");
        }
        db.commit().expect("it is committed");
        let (entries, level) = root_entries(&mut db);
        assert!(level >= 3, "a tree of four levels or more");
        let Node::Page(first) = &entries[0].1 else { panic!("a branch read has pages under it") };
        let (under, _) = entries_of(&mut db, &first.child, level);
        db.begin().expect("it begins");
        for key in (0..30_000_u32).map(u32::to_be_bytes).take_while(|key| key[..] < under[1].0[..]) {
            assert_eq!(db.delete(b"t", &key), Ok(true));
        }
        db.commit().expect("it is committed");
        let (entries, level) = root_entries(&mut db);
        let Node::Page(first) = &entries[0].1 else { panic!("a branch read has pages under it") };
        let below = entries_of(&mut db, &first.child, level);
        assert!(fenced(&mut db, below));
    }

    /// A key of 1,200 bytes the same and then the four of `key`: its separators are as long, so a branch holds few
    /// and a tree of a few thousand keys is tall.
    fn long(key: u32) -> Vec<u8> {
        let mut long = vec![0x41; 1200];
        long.extend_from_slice(&key.to_be_bytes());
        long
    }

    /// A root that gives way to its first child, which the same write changed and so wrote again: the keys the root's
    /// other entries covered are gone, and have changed since the commit before, though the page that covers them now
    /// is this commit's and its entries are as they were. As one it did not write, either way.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_root_that_gives_way_has_changed_what_its_other_entries_covered() {
        for written in [true, false] {
            let mut db = tall();
            let since = db.commits[db.commits.len() - 1].seq;
            let (entries, level) = root_entries(&mut db);
            let second = entries[1].0.to_vec();
            db.begin().expect("it begins");
            let gone = (0..40_000).map(long).filter(|key| key[..] >= second[..]);
            gone.for_each(|key| assert_eq!(db.delete(b"t", &key), Ok(true)));
            if written {
                db.put(b"t", &long(0), &[9; 8]).expect("it is put");
            }
            db.commit().expect("it is committed");
            assert_eq!(root_entries(&mut db).1, level - 1, "the root gave way");
            for key in (0..40_000).map(long).filter(|key| key[..] >= second[..]).step_by(997) {
                let one = (Bound::Included(key.clone()), Bound::Included(key));
                assert_eq!(db.changed_since(At::Newest, b"t", &one, since), Ok(true), "written {written}");
            }
        }
    }

    /// A catalog of several leaves whose root gives way to its first, which it kept as it lies, once every name after
    /// that leaf is dropped: the names dropped have changed since the commit before.
    #[test]
    fn a_catalog_that_gives_way_to_its_first_leaf_has_changed_the_names_it_dropped() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for name in 0..200_u32 {
            db.put(&name.to_be_bytes(), b"k", b"v").expect("it is put");
        }
        db.commit().expect("it is committed");
        let since = db.commits[db.commits.len() - 1].seq;
        let (entries, level) = catalog_entries(&mut db);
        assert!(level == 1 && entries.len() > 2, "a catalog of two levels");
        let second = entries[1].0.to_vec();
        db.begin().expect("it begins");
        for name in (0..200_u32).map(u32::to_be_bytes).filter(|name| name[..] >= second[..]) {
            assert_eq!(db.drop_tree(&name), Ok(true));
        }
        db.commit().expect("it is committed");
        assert_eq!(db.commits[db.commits.len() - 1].height, 1, "the catalog gave way to a leaf");
        let dropped = (Bound::Included(second.clone()), Bound::Unbounded);
        assert_eq!(db.names_changed_since(At::Newest, &dropped, since), Ok(true), "the names dropped");
        let one = (Bound::Included(second.clone()), Bound::Included(second));
        assert_eq!(db.names_changed_since(At::Newest, &one, since), Ok(true), "one name dropped");
    }

    /// The same a level up: a catalog of three levels whose root gives way to its first branch, which holds more than
    /// one entry, kept as it lies or written again for a name changed under it. Its last entry covers the names
    /// dropped, and its interval was not moved: only the root's says they changed.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its catalog: see `three_levels`")]
    fn a_catalog_that_gives_way_to_its_first_branch_has_changed_the_names_it_dropped() {
        let named = |n: u32| [vec![b'n'; 600], n.to_be_bytes().to_vec()].concat();
        for written in [true, false] {
            let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
            db.begin().expect("it begins");
            for name in 0..800_u32 {
                db.put(&named(name), b"k", b"v").expect("it is put");
            }
            db.commit().expect("it is committed");
            let since = db.commits[db.commits.len() - 1].seq;
            let (entries, level) = catalog_entries(&mut db);
            assert!(level >= 2 && entries.len() > 1, "a catalog of three levels or more");
            let second = entries[1].0.to_vec();
            db.begin().expect("it begins");
            for name in (0..800_u32).map(named).filter(|name| name[..] >= second[..]) {
                assert_eq!(db.drop_tree(&name), Ok(true));
            }
            if written {
                db.put(&named(0), b"k", b"w").expect("it is put");
            }
            db.commit().expect("it is committed");
            assert_eq!(db.commits[db.commits.len() - 1].height, level, "the catalog gave way to its first branch");
            let dropped = (Bound::Included(second.clone()), Bound::Unbounded);
            assert_eq!(db.names_changed_since(At::Newest, &dropped, since), Ok(true), "written {written}");
            let one = (Bound::Included(second.clone()), Bound::Included(second.clone()));
            assert_eq!(db.names_changed_since(At::Newest, &one, since), Ok(true), "written {written}");
        }
    }

    /// A tree of seven levels or more, of 40,000 long keys.
    fn tall() -> Db<Memory> {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for key in 0..40_000 {
            db.put(b"t", &long(key), &[7; 8]).expect("it is put");
        }
        db.commit().expect("it is committed");
        assert!(root_entries(&mut db).1 >= 6, "a tree of seven levels or more");
        db
    }

    /// Delete, in one write, every long key from `from` and before `to`.
    fn delete_long(db: &mut Db<Memory>, from: &[u8], to: Option<&[u8]>) {
        db.begin().expect("it begins");
        let keys = (0..40_000).map(long).filter(|key| key[..] >= *from && to.is_none_or(|to| key[..] < *to));
        keys.for_each(|key| assert_eq!(db.delete(b"t", &key), Ok(true)));
        db.commit().expect("it is committed");
    }

    /// The branch `depth` first entries down from the root, read from the file, and the level under it.
    fn first_down(db: &mut Db<Memory>, depth: usize) -> (Vec<(Sep, Node)>, u8) {
        let (mut entries, mut level) = root_entries(db);
        for _ in 0..depth {
            let Node::Page(first) = &entries[0].1 else { panic!("a branch read has pages under it") };
            (entries, level) = entries_of(db, &first.child, level);
        }
        (entries, level)
    }

    /// Down the first entries from the root to the leaves, each branch's first separator is the one its parent holds
    /// for it, and the root's is of no bytes. Say how many branches under the root it held to that.
    fn fenced_down(db: &mut Db<Memory>) -> usize {
        let (mut entries, mut level) = root_entries(db);
        assert!(entries[0].0.is_empty(), "the root's first separator is its fence");
        let mut depth = 0;
        while level > 1 {
            let Node::Page(first) = &entries[0].1 else { panic!("a branch read has pages under it") };
            let (under, below) = entries_of(db, &first.child, level);
            assert_eq!(
                under[0].0, entries[0].0,
                "{depth} down: a branch's first separator is the one its parent holds"
            );
            (entries, level, depth) = (under, below, depth + 1);
        }
        depth
    }

    /// A root gives way to a branch that was not first: the root's fence is that branch's, and every first branch under
    /// it, kept as a page, is written again to hold it.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_root_gives_way_and_the_branches_down_its_first_entries_hold_the_root_s_fence() {
        let mut db = tall();
        let (entries, level) = root_entries(&mut db);
        delete_long(&mut db, &[], Some(&entries[1].0));
        assert!(root_entries(&mut db).1 < level, "the root gave way");
        assert!(fenced_down(&mut db) >= 4);
    }

    /// A root gives way to a branch that was not first, and it to its own first: the second is fenced anew though it was
    /// first, and so is each first branch under it.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_root_gives_way_twice_and_the_branches_down_its_first_entries_hold_the_root_s_fence() {
        let mut db = tall();
        let (entries, level) = root_entries(&mut db);
        let (under, _) = {
            let Node::Page(second) = &entries[1].1 else { panic!("a branch read has pages under it") };
            entries_of(&mut db, &second.child, level)
        };
        delete_long(&mut db, &under[1].0, None);
        delete_long(&mut db, &[], Some(&entries[1].0));
        assert!(root_entries(&mut db).1 < level - 1, "the root gave way twice");
        assert!(fenced_down(&mut db) >= 3);
    }

    /// Under a root that does not give way, a branch whose first child comes to hold nothing: the branch after it, and
    /// every first branch under that, is written again to hold the fence, at each depth it is done at.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_that_comes_first_and_the_branches_down_its_first_entries_hold_the_fence() {
        for depth in 1..=3 {
            let mut db = tall();
            let (entries, _) = first_down(&mut db, depth);
            delete_long(&mut db, &[], Some(&entries[1].0));
            assert!(fenced_down(&mut db) >= 5, "{depth}");
        }
    }

    #[test]
    fn verifying_leaves_the_user_pages_for_the_reads_that_need_them() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for n in 0..100u32 {
            db.put(b"t", &n.to_be_bytes(), &[7; 250]).expect("it is put");
        }
        db.commit().expect("it commits");
        let pages = tree_pages(&mut db);
        assert!(pages.len() > 4);
        db.forget();
        let before = db.store().pages_read();
        db.verify(Seq::NONE).expect("it verifies");
        assert!(db.store().pages_read() - before > pages.len() as u64, "the tree and its catalog were read");
        assert!(pages.iter().all(|page| !db.kept.has(*page)), "a walk leaves no user pages in the cache");
        let key = 7u32.to_be_bytes();
        assert!(db.get(At::Newest, b"t", &key).expect("it is read").is_some());
        assert!(pages.iter().any(|page| db.kept.has(*page)), "the read keeps its own pages");
    }

    /// Every page of the newest commit's tree `t`, but those of keys and values in pages of their own.
    fn tree_pages(db: &mut Db<Memory>) -> BTreeSet<PageNumber> {
        let newest = db.commits[db.commits.len() - 1];
        let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
        let Some(Node::Page(root)) = tree.root else { panic!("a tree committed is a page") };
        let mut pages = BTreeSet::from([root.child.page]);
        let (mut children, mut level) = (vec![root.child], tree.height);
        while level > 1 {
            let mut below = Vec::new();
            for child in &children {
                for (_, entry) in entries_of(db, child, level).0 {
                    let Node::Page(entry) = entry else { panic!("a branch read has pages under it") };
                    pages.insert(entry.child.page);
                    below.push(entry.child);
                }
            }
            (children, level) = (below, level - 1);
        }
        pages
    }

    /// How many pages of tree `t` a write makes anew: those it has that the commit before did not.
    fn written_anew(db: &mut Db<Memory>, write: impl FnOnce(&mut Db<Memory>)) -> usize {
        let before = tree_pages(db);
        db.begin().expect("it begins");
        write(db);
        db.commit().expect("it is committed");
        tree_pages(db).difference(&before).count()
    }

    /// The last long key before `next`, or the last of all.
    fn last_before(next: Option<&[u8]>) -> Vec<u8> {
        let before = (0..40_000).map(long).take_while(|key| next.is_none_or(|next| key[..] < *next));
        before.last().expect("there is a key before it")
    }

    /// A row put writes again the pages on the way down to it and no others: down the last entries, and down the first
    /// and then the last.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_row_put_writes_again_only_the_pages_on_its_way_down() {
        let mut db = tall();
        let (entries, level) = root_entries(&mut db);
        for key in [last_before(None), last_before(Some(&entries[1].0))] {
            let anew = written_anew(&mut db, |db| assert_eq!(db.put(b"t", &key, &[8; 8]), Ok(true)));
            assert_eq!(anew, usize::from(level) + 1);
        }
    }

    /// Under a root that does not give way, a branch after its first whose own first child comes to hold nothing: the
    /// branch it has after that child, kept as a page, is written again to hold its fence, as the root's first is.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_under_the_root_s_last_entry_whose_first_child_holds_nothing_holds_its_fence() {
        let mut db = tall();
        let (root, level) = root_entries(&mut db);
        let Some((separator, Node::Page(last))) = root.last() else { panic!("a branch read has pages under it") };
        let (under, _) = entries_of(&mut db, &last.child, level);
        delete_long(&mut db, separator, Some(&under[1].0));
        let (root, level) = root_entries(&mut db);
        let Some((separator, Node::Page(last))) = root.last() else { panic!("a branch read has pages under it") };
        let (under, below) = entries_of(&mut db, &last.child, level);
        assert_eq!(&under[0].0, separator, "a branch's first separator is the one its parent holds");
        let Node::Page(first) = &under[0].1 else { panic!("a branch read has pages under it") };
        let (first_under, _) = entries_of(&mut db, &first.child, below);
        assert_eq!(first_under[0].0, under[0].0, "and so is its first branch's");
    }

    /// A root left one child, a branch of one leaf kept as a page, gives way through it to the leaf: the tree is that
    /// leaf, and holds what it did.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_root_gives_way_through_a_branch_of_one_down_to_a_leaf() {
        let (mut db, _) = three_levels();
        let (entries, level) = root_entries(&mut db);
        assert_eq!(level, 2, "a tree of three levels");
        let Some((separator, Node::Page(last))) = entries.last() else { panic!("a branch read has pages under it") };
        let (under, _) = entries_of(&mut db, &last.child, level);
        let delete = |db: &mut Db<Memory>, from: &[u8], to: &[u8]| {
            db.begin().expect("it begins");
            let keys = (0..2000_u32).map(u32::to_be_bytes).filter(|key| key[..] >= *from && key[..] < *to);
            keys.for_each(|key| assert_eq!(db.delete(b"t", &key), Ok(true)));
            db.commit().expect("it is committed");
        };
        // The last branch left one leaf, which is committed so, and then all before it.
        delete(&mut db, &under[1].0, &[0xFF; 5]);
        delete(&mut db, &[], separator);
        let newest = db.commits[db.commits.len() - 1];
        let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
        assert_eq!(tree.height, 1, "the tree is a leaf");
        let held =
            (0..2000_u32).map(u32::to_be_bytes).filter(|key| key[..] >= separator[..] && key[..] < under[1].0[..]);
        let all = (Bound::Unbounded, Bound::Unbounded);
        assert_eq!(db.count(At::Newest, b"t", &all), Ok(held.count() as u64));
    }

    /// A root of one entry gives way to what is under it, though it has the page it was read from and its entry came
    /// to one page: it is not that page written over (W38), held entry by entry or as its page (W39). No commit
    /// writes a root of one entry, so one is made here by hand, over a tree's own root, with the page a writer lays
    /// for it: what a file made elsewhere could hold.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_root_of_one_entry_that_has_its_page_gives_way_and_is_not_written_over() {
        for as_its_page in [false, true] {
            let (mut db, _) = three_levels();
            let newest = db.commits[db.commits.len() - 1];
            let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
            let Some(Node::Page(under)) = &tree.root else { panic!("a tree committed is a page") };
            let wide = tree.layout.summary();
            let mut page = vec![0; 4096];
            let mut writer = branch::Writer::new(&mut page, under.child.stamp, &[], wide as u8).expect("it is begun");
            let entry = branch::Entry { key: Part::whole(&[]), child: under.child, summary: &under.summary[..wide] };
            writer.push(&entry).expect("a page holds one entry");
            writer.finish();
            db.begin().expect("it begins");
            assert_eq!(db.put(b"t", &7_u32.to_be_bytes(), &[8; 1000]), Ok(true));
            let write = db.write.as_mut().expect("a write is open");
            let held = write.trees.get_mut(&b"t"[..]).and_then(Option::as_mut).expect("the write has the tree");
            let root = held.root.take().expect("it has a root");
            assert!(matches!(&root, Node::Over(..)), "the root read is held as its page");
            held.root = Some(match as_its_page {
                true => {
                    // Under a page of no number the file has: it is in no tree, and nothing is asked after it.
                    let nowhere = Child { page: PageNumber::new(1 << 40).expect("a page"), ..under.child };
                    let mut over = Over::of(page.into(), &nowhere).expect("a page of an entry");
                    *over.child_mut(0) = root;
                    Node::Over(Rc::new(over), Read::default())
                }
                false => {
                    let over = Read { was: Some(page.into()), ..Read::default() };
                    Node::Branch(Rc::new(vec![(Sep::from(&[][..]), root)]), over)
                }
            });
            held.height += 1;
            let laid = db.entries_laid();
            db.commit().expect("it is committed");
            assert_eq!(db.entries_laid(), laid, "and what it gave way to was written over its separators");
            let newest = db.commits[db.commits.len() - 1];
            let after = db.committed(newest, b"t").expect("it is read").expect("it is there");
            assert_eq!(after.height, tree.height, "the root of one gave way to the root under it");
            assert_eq!(db.get(At::Newest, b"t", &7_u32.to_be_bytes()), Ok(Some(vec![8; 1000])));
            let all = (Bound::Unbounded, Bound::Unbounded);
            assert_eq!(db.count(At::Newest, b"t", &all), Ok(2000));
        }
    }

    /// And a root of one entry held as its page, over a leaf and over a branch held as its page, which nothing sees to
    /// entry by entry before it is written, its one child holding its fence already, gives way to that child (W39).
    #[test]
    fn a_root_of_one_entry_held_as_its_page_gives_way_to_what_is_under_it() {
        for rows in [1_u32, 6] {
            let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
            db.begin().expect("it begins");
            for key in 0..rows {
                db.put(b"t", &key.to_be_bytes(), &[7; 1000]).expect("it is put");
            }
            db.commit().expect("it is committed");
            let newest = db.commits[db.commits.len() - 1];
            let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
            let Some(Node::Page(under)) = &tree.root else { panic!("a tree committed is a page") };
            assert_eq!(tree.height, if rows == 1 { 1 } else { 2 }, "a leaf, and a root of leaves");
            let wide = tree.layout.summary();
            let mut page = vec![0; 4096];
            let mut writer = branch::Writer::new(&mut page, under.child.stamp, &[], wide as u8).expect("it is begun");
            let entry = branch::Entry { key: Part::whole(&[]), child: under.child, summary: &under.summary[..wide] };
            writer.push(&entry).expect("a page holds one entry");
            writer.finish();
            db.begin().expect("it begins");
            assert_eq!(db.put(b"t", &0_u32.to_be_bytes(), &[8; 1000]), Ok(true));
            let write = db.write.as_mut().expect("a write is open");
            let held = write.trees.get_mut(&b"t"[..]).and_then(Option::as_mut).expect("the write has the tree");
            let root = held.root.take().expect("it has a root");
            assert_eq!(matches!(root, Node::Over(..)), rows > 1, "a root of leaves is held as its page");
            // Under a page of no number the file has: it is in no tree, and nothing is asked after it.
            let nowhere = Child { page: PageNumber::new(1 << 40).expect("a page"), ..under.child };
            let mut over = Over::of(page.into(), &nowhere).expect("a page of an entry");
            *over.child_mut(0) = root;
            held.root = Some(Node::Over(Rc::new(over), Read::default()));
            held.height = tree.height + 1;
            db.commit().expect("it is committed");
            let newest = db.commits[db.commits.len() - 1];
            let after = db.committed(newest, b"t").expect("it is read").expect("it is there");
            assert_eq!(after.height, tree.height, "{rows}: the root of one gave way to what is under it");
            assert_eq!(db.get(At::Newest, b"t", &0_u32.to_be_bytes()), Ok(Some(vec![8; 1000])));
            let last = (rows - 1).to_be_bytes();
            assert_eq!(db.get(At::Newest, b"t", &last), Ok(Some(vec![if rows == 1 { 8 } else { 7 }; 1000])));
        }
    }

    /// Under a branch held as its page, a leaf every row of which is deleted comes to nothing, and the branch is
    /// written entry by entry from its page (W39): the keys the leaf covered are the entry's before it, or the next's
    /// if it was first, and have changed since, and what is under an entry further off has not. Of a root over leaves
    /// and of a branch under a root, and of its first leaf, one within it and its last.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_leaf_that_comes_to_nothing_under_a_branch_held_as_its_page_has_changed_its_keys() {
        for (rows, emptied) in [(15_u32, 0), (15, 1), (15, 2), (2000, 0), (2000, 1), (2000, 2)] {
            let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
            db.begin().expect("it begins");
            for key in 0..rows {
                db.put(b"t", &key.to_be_bytes(), &[7; 1000]).expect("it is put");
            }
            db.commit().expect("it is committed");
            // The branch over leaves that the second entry of each branch above it leads to, and the key its keys
            // are before.
            let (mut entries, mut level) = root_entries(&mut db);
            let mut before: Option<Bytes> = None;
            while level > 1 {
                assert!(entries.len() > 2, "a branch of three entries or more");
                before = Some(entries[2].0.to_vec());
                let Node::Page(second) = &entries[1].1 else { panic!("a branch read has pages under it") };
                (entries, level) = entries_of(&mut db, &second.child, level);
            }
            assert_eq!(before.is_some(), rows > 15, "a root of leaves, and a branch under a root");
            assert!(entries.len() >= 4, "a branch of four leaves or more");
            let separators: Vec<Bytes> = entries.iter().map(|(separator, _)| separator.to_vec()).collect();
            let which = [0, 1, separators.len() - 1][emptied];
            let moved = if which == 0 { 1 } else { which - 1 };
            let far = (0..separators.len()).find(|at| *at != which && *at != moved).expect("there are four");
            let under = |at: usize| -> Vec<[u8; 4]> {
                let high = separators.get(at + 1).or(before.as_ref());
                let keys = (0..rows).map(u32::to_be_bytes);
                keys.filter(|key| key[..] >= separators[at][..] && high.is_none_or(|high| key[..] < high[..])).collect()
            };
            let (gone, kept) = (under(which), under(far));
            assert!(!gone.is_empty() && !kept.is_empty(), "each leaf has keys");
            let since = db.commits[db.commits.len() - 1].seq;
            db.begin().expect("it begins");
            for key in &gone {
                assert_eq!(db.delete(b"t", key), Ok(true));
            }
            db.commit().expect("it is committed");
            let one = |key: &[u8; 4]| (Bound::Included(key.to_vec()), Bound::Included(key.to_vec()));
            for key in &gone {
                assert_eq!(db.changed_since(At::Newest, b"t", &one(key), since), Ok(true), "{rows}, {emptied}");
                assert_eq!(db.get(At::Newest, b"t", key), Ok(None));
            }
            assert_eq!(db.changed_since(At::Newest, b"t", &one(&kept[0]), since), Ok(false), "{rows}, {emptied}");
            assert_eq!(db.get(At::Newest, b"t", &kept[0]), Ok(Some(vec![7; 1000])));
        }
    }

    /// Inside a write, the row with a number of rows before it is found past a branch held as its page by what the
    /// page says is under each child the write did not read, and so is how many rows are before a key (W39).
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_row_is_selected_inside_a_write_past_a_branch_held_as_its_page() {
        let (mut db, _) = three_levels();
        db.begin().expect("it begins");
        // Under the root's first entry: the write reads one leaf of that branch, and of the root one branch.
        assert_eq!(db.put(b"t", &1_u32.to_be_bytes(), &[8; 1000]), Ok(true));
        for n in (0..2000_u32).step_by(97).chain([1999]) {
            let row = db.select(At::Writing, b"t", u64::from(n)).expect("it is selected");
            assert_eq!(row.map(|(key, _)| key), Some(n.to_be_bytes().to_vec()), "the row with {n} before it");
            assert_eq!(db.rank(At::Writing, b"t", &n.to_be_bytes()), Ok(u64::from(n)), "the rows before {n}");
        }
        assert_eq!(db.select(At::Writing, b"t", 2000), Ok(None));
        db.commit().expect("it is committed");
        assert_eq!(db.count(At::Newest, b"t", &(Bound::Unbounded, Bound::Unbounded)), Ok(2000));
    }

    /// A scan inside a write, through a root held as its page, gives the rows of its range in order and backward,
    /// whatever its ends are and wherever they fall among the root's entries, and goes to the entries its range
    /// covers and no other (W39): a scan of one key under the root's last entry reads the branch it is under and its
    /// leaf, and one that ends before the key an entry begins at reads nothing of that entry.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri, for the size of its tree: see `three_levels`")]
    fn a_scan_inside_a_write_goes_to_the_entries_its_range_covers() {
        let (mut db, _) = three_levels();
        let (entries, _) = root_entries(&mut db);
        let separators: Vec<Bytes> = entries.iter().map(|(separator, _)| separator.to_vec()).collect();
        let keys: Vec<Bytes> = (0..2000_u32).map(|key| key.to_be_bytes().to_vec()).collect();
        db.begin().expect("it begins");
        // Under the root's first entry: the write has the root as its page, and one branch read under it.
        assert_eq!(db.put(b"t", &keys[1], &[8; 1000]), Ok(true));
        let write = db.write.as_ref().expect("a write is open");
        let held = write.trees.get(&b"t"[..]).and_then(Option::as_ref).expect("the write has the tree");
        assert!(matches!(held.root, Some(Node::Over(..))), "the root is held as its page");
        let last = separators.len() - 1;
        let points = [
            keys[0].clone(),
            keys[700].clone(),
            separators[1].clone(),
            separators[2].clone(),
            separators[last].clone(),
            keys[1999].clone(),
            vec![0xFF; 5],
        ];
        let ends = |point: &Bytes| [Bound::Included(point.clone()), Bound::Excluded(point.clone())];
        let mut starts: Vec<Bound<Bytes>> = points.iter().flat_map(ends).collect();
        starts.push(Bound::Unbounded);
        for start in &starts {
            for end in &starts {
                for backward in [false, true] {
                    let range = (start.clone(), end.clone());
                    let mut within: Vec<&Bytes> = keys.iter().filter(|key| range.contains(*key)).collect();
                    if backward {
                        within.reverse();
                    }
                    let rows = db.scan(At::Writing, b"t", &range, backward, usize::MAX).expect("it is scanned");
                    let found: Vec<&Bytes> = rows.iter().map(|(key, _)| key).collect();
                    assert!(found == within, "{start:?} to {end:?}, backward {backward}: {} rows", found.len());
                }
            }
        }
        // What a scan reads from the file, with nothing kept: of one key under the root's last entry, the branch and
        // the leaf; of the last key before the root's third entry begins, to that key and not it, the same.
        let read = |db: &mut Db<Memory>, range: &Range| {
            db.forget();
            let before = db.store.pages_read();
            assert_eq!(db.scan(At::Writing, b"t", range, false, usize::MAX).expect("it is scanned").len(), 1);
            db.store.pages_read() - before
        };
        let one = (Bound::Included(keys[1999].clone()), Bound::Included(keys[1999].clone()));
        assert_eq!(read(&mut db, &one), 2, "a key under the root's last entry");
        let before = keys.iter().rfind(|key| key[..] < separators[2][..]).expect("a key is before it");
        let to = (Bound::Included(before.clone()), Bound::Excluded(separators[2].clone()));
        assert_eq!(read(&mut db, &to), 2, "to the key the root's third entry begins at");
        db.commit().expect("it is committed");
    }

    /// A branch held as its page that comes first under its parent once all before it hold nothing is fenced anew as
    /// one read entry by entry is: its first child, a branch the write did not read, is read in and written again to
    /// hold the fence, and so on down (W39). Of a tall tree whose separators lie whole in their pages, which those of
    /// [`tall`] do not: a branch of that tree is never held as its page. Each key is a prefix as long as a page takes
    /// and nearly as much again, so a branch holds few.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_held_as_its_page_that_comes_first_and_the_branches_down_its_first_entries_hold_the_fence() {
        let key = |n: u32| [vec![0x41; 1008], n.to_be_bytes().to_vec()].concat();
        const KEYS: u32 = 12_000;
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for n in 0..KEYS {
            db.put(b"t", &key(n), &[7; 8]).expect("it is put");
        }
        db.commit().expect("it is committed");
        // The first branch down the first entries that has three entries or more: with its first child holding
        // nothing it does not give way, were it the root.
        let (height, mut depth) = (root_entries(&mut db).1, 0);
        let (mut entries, mut level) = first_down(&mut db, depth);
        while entries.len() < 3 && level > 3 {
            depth += 1;
            (entries, level) = first_down(&mut db, depth);
        }
        assert!(entries.len() > 2 && level >= 3, "a branch of three entries or more, over branches of branches");
        let Node::Page(second) = &entries[1].1 else { panic!("a branch read has pages under it") };
        let (under, _) = entries_of(&mut db, &second.child, level);
        assert!(under.len() > 1, "a branch of two entries or more");
        // A key under the second entry of the branch's second child: the write reads that child, and not its first.
        let within = (0..KEYS).map(key).find(|key| key[..] >= under[1].0[..]).expect("a key is under it");
        db.begin().expect("it begins");
        assert_eq!(db.put(b"t", &within, &[9; 8]), Ok(true));
        let write = db.write.as_ref().expect("a write is open");
        let held = write.trees.get(&b"t"[..]).and_then(Option::as_ref).expect("the write has the tree");
        // The branches down the first entries are under a fence of no bytes, which shares no prefix with their other
        // separators: those go on elsewhere, and the branch is held entry by entry. Its second child is its page.
        let child = |node: &'_ Node, nth: usize| match node {
            Node::Branch(entries, _) => entries[nth].1.clone(),
            Node::Over(over, _) => over.at(nth).expect("the write read the child").clone(),
            _ => panic!("the write has a branch there"),
        };
        let mut branch = held.root.clone().expect("it has a root");
        for _ in 0..depth {
            branch = child(&branch, 0);
        }
        assert!(matches!(child(&branch, 1), Node::Over(..)), "the second child, which the write read, is its page");
        let first = (0..KEYS).map(key).filter(|key| key[..] < entries[1].0[..]);
        first.for_each(|key| assert_eq!(db.delete(b"t", &key), Ok(true)));
        db.commit().expect("it is committed");
        assert_eq!(root_entries(&mut db).1, height, "the root did not give way");
        assert!(fenced_down(&mut db) >= 3);
        assert_eq!(db.get(At::Newest, b"t", &within), Ok(Some(vec![9; 8])));
        assert_eq!(db.count(At::Newest, b"t", &(Bound::Unbounded, Bound::Unbounded)).map(|rows| rows > 0), Ok(true));
    }

    /// A root of two entries is one of more than one: with a row put over under it, it stands, written over at the
    /// entry read, and no entry of it is laid (W38, W39).
    #[test]
    fn a_root_of_two_entries_stands_and_is_written_over() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for key in 0..6_u32 {
            db.put(b"t", &key.to_be_bytes(), &[7; 1000]).expect("it is put");
        }
        db.commit().expect("it is committed");
        let (entries, level) = root_entries(&mut db);
        assert_eq!((entries.len(), level), (2, 1), "a root of two leaves");
        let since = db.commits[db.commits.len() - 1].seq;
        db.begin().expect("it begins");
        assert_eq!(db.put(b"t", &0_u32.to_be_bytes(), &[8; 1000]), Ok(true));
        let laid = db.entries_laid();
        db.commit().expect("it is committed");
        assert_eq!(db.entries_laid(), laid, "no entry of the root was laid");
        let newest = db.commits[db.commits.len() - 1];
        let after = db.committed(newest, b"t").expect("it is read").expect("it is there");
        assert!(after.swapped <= since, "and the root did not give way");
        assert_eq!(db.get(At::Newest, b"t", &0_u32.to_be_bytes()), Ok(Some(vec![8; 1000])));
        assert_eq!(db.get(At::Newest, b"t", &5_u32.to_be_bytes()), Ok(Some(vec![7; 1000])));
    }

    /// A key is under the entry of a branch held as its page that its bytes say, whatever the separators share and
    /// however they begin (W41): the last entry whose separator, the page's prefix and then what the entry has, is not
    /// past the key, and the first if none. Of pages with a prefix and with none, under a fence of no bytes and under
    /// one of some, whose separators share nothing or share bytes, are told apart within eight bytes past what they
    /// share or only after, end where another goes on, and end with a byte that is zero. Each key looked for is a
    /// separator, one with a byte more or a byte fewer, or begins otherwise. A separator is read where it lies for
    /// its number once, by the first search that comes to it: the searches of a page read no more separators for
    /// their numbers than it has, and a key looked for again reads only the separators whose first eight bytes
    /// are its own, by halving among them.
    #[test]
    fn a_key_is_under_the_entry_its_bytes_say_whatever_the_separators_share_or_begin_with() {
        let child = Child {
            page: PageNumber::new(9).expect("a page"),
            checksum: 0,
            stamp: Seq::NONE,
            interval: Seq::NONE,
            count: 1,
            hash: [0; 16],
        };
        // What follows what the separators share: none, one, two and three bytes of a zero, a letter and the
        // greatest byte, in order.
        let mut tails: Vec<Vec<u8>> = Vec::from([Vec::new()]);
        for len in 1..=3_u32 {
            for digits in 0..3_u32.pow(len) {
                tails.push((0..len).map(|at| [0, b'm', 0xff][(digits / 3_u32.pow(at) % 3) as usize]).collect());
            }
        }
        tails.sort();
        assert_eq!(tails.len(), 40);
        let (mut looked, mut read, mut told_by_number) = (0_u64, 0_u64, 0_u64);
        for prefix in [&b""[..], b"p:"] {
            for fence in [&b""[..], b"k"] {
                for shared in [&b""[..], b"k", b"kept/"] {
                    // Eight bytes every tail follows: then the first eight bytes past what is shared tell none apart.
                    for middle in [&b""[..], b"12345678"] {
                        for step in [1, 3, 40] {
                            let mut heres: Vec<Vec<u8>> =
                                tails.iter().step_by(step).map(|tail| [shared, middle, tail].concat()).collect();
                            heres.retain(|here| here.as_slice() > fence);
                            heres.insert(0, fence.to_vec());
                            let mut page = vec![0; 16_384];
                            let mut writer = branch::Writer::new(&mut page, Seq::NONE, prefix, 0).expect("it is begun");
                            for here in &heres {
                                let entry = branch::Entry { key: Part::whole(here), child, summary: &[] };
                                writer.push(&entry).expect("a page holds it");
                            }
                            writer.finish();
                            let over = Over::of(page.into(), &child).expect("a page of entries");
                            assert_eq!(over.len(), heres.len());
                            let whole: Vec<Vec<u8>> = heres.iter().map(|here| [prefix, here].concat()).collect();
                            let mut keys: Vec<Vec<u8>> = Vec::from([Vec::new(), b"o".to_vec(), b"q:kept/".to_vec()]);
                            keys.push(prefix.to_vec());
                            for separator in &whole {
                                keys.push(separator.clone());
                                keys.push([separator.as_slice(), &[0]].concat());
                                keys.push([separator.as_slice(), b"z"].concat());
                                keys.push(separator[..separator.len().saturating_sub(1)].to_vec());
                                let mut other = separator.clone();
                                if let Some(last) = other.last_mut() {
                                    *last = last.wrapping_add(1);
                                }
                                keys.push(other);
                            }
                            for tail in &tails {
                                keys.push([prefix, shared, tail].concat());
                                keys.push([prefix, shared, middle, tail, b"1"].concat());
                            }
                            let mut for_numbers = 0;
                            for key in &keys {
                                let says = whole[1..].iter().filter(|separator| separator.as_slice() <= key).count();
                                let (mut ordered, mut first) = (0, 0);
                                let under = over.under(key, &mut ordered, &mut first);
                                assert_eq!(under, says, "{key:?} under {whole:?}");
                                assert_eq!(ordered, 1, "the page's prefix, once");
                                // Looked for again, no more of the page is read than a halving among the separators
                                // that begin as the key does for eight bytes past what is shared.
                                let (mut ordered, mut separators) = (0, 0);
                                assert_eq!(over.under(key, &mut ordered, &mut separators), says, "{key:?} again");
                                let rest = key.strip_prefix(prefix).and_then(|rest| rest.strip_prefix(shared));
                                let begin_alike = rest.map_or(0, |rest| {
                                    let begins = |bytes: &[u8]| bytes[..bytes.len().min(8)].to_vec();
                                    let number = |bytes: &[u8]| {
                                        let mut number = [begins(bytes), vec![0; 8]].concat()[..8].to_vec();
                                        number[7] |= 1;
                                        number
                                    };
                                    let alike = |here: &&Vec<u8>| number(&here[shared.len()..]) == number(rest);
                                    heres[1..].iter().filter(alike).count() as u64
                                });
                                let most = u64::from(u64::BITS - begin_alike.leading_zeros());
                                assert!(separators <= most, "{separators} read for {begin_alike} alike: {key:?}");
                                assert!(first >= separators, "{first} at first and {separators} again: {key:?}");
                                for_numbers += first - separators;
                                looked += 1;
                                read += separators;
                                told_by_number += u64::from(separators == 0);
                            }
                            assert!(for_numbers > 0 || heres.len() == 1, "{whole:?}");
                            assert!(for_numbers < heres.len() as u64, "{for_numbers} read for numbers: {whole:?}");
                        }
                    }
                }
            }
        }
        assert!(looked > 10_000 && told_by_number > looked / 2 && read > 5_000, "{looked} {told_by_number} {read}");
    }

    /// A page whose separators are not in order is no page a writer lays, and a store that laid a page believes it
    /// without a pass over its order (W26): a key looked for under one is answered some entry the page has, and
    /// nothing is read outside the page or the numbers. Here the second separator and the last share six bytes,
    /// one between is shorter than that, and one differs from them within it.
    #[test]
    fn a_key_looked_for_under_a_page_whose_separators_are_not_in_order_is_answered_an_entry_it_has() {
        let child = Child {
            page: PageNumber::new(9).expect("a page"),
            checksum: 0,
            stamp: Seq::NONE,
            interval: Seq::NONE,
            count: 1,
            hash: [0; 16],
        };
        let heres: [&[u8]; 7] = [b"", b"kept/zz", b"k", b"kept/a", b"", b"kept/zzzzzzzzzzzz", b"kept/zb"];
        let mut page = vec![0; 4_096];
        let mut writer = branch::Writer::new(&mut page, Seq::NONE, b"", 0).expect("it is begun");
        for here in heres {
            writer.push(&branch::Entry { key: Part::whole(here), child, summary: &[] }).expect("a page holds it");
        }
        writer.finish();
        let over = Over::of(page.into(), &child).expect("a page of entries, each whole where it lies");
        let keys: [&[u8]; 9] =
            [b"", b"a", b"k", b"kept/", b"kept/a", b"kept/z", b"kept/zb", b"kept/zzzzzzzzzzzz", b"z"];
        for key in keys {
            let (mut ordered, mut separators) = (0, 0);
            assert!(over.under(key, &mut ordered, &mut separators) < heres.len(), "{key:?}");
            assert!(separators <= 3, "{separators} read for {key:?}");
        }
    }

    /// A branch held as its page is written over that page only under the fence it was read under (W38): the bytes of
    /// the page's prefix and then of its first separator, every one of both and none more. Of pages with a prefix and
    /// with none, whose first separator has no byte, a few, or more than a compare of eight at a time takes at once.
    #[test]
    fn a_branch_held_as_its_page_is_under_the_fence_its_page_has_and_under_no_other() {
        let child = Child {
            page: PageNumber::new(9).expect("a page"),
            checksum: 0,
            stamp: Seq::NONE,
            interval: Seq::NONE,
            count: 1,
            hash: [0; 16],
        };
        let mut asked = 0;
        for prefix in [&b""[..], b"p:", b"a prefix of more than eight bytes:"] {
            for first in [&b""[..], b"k", b"kept/a", b"a first separator of more than sixteen bytes"] {
                let mut page = vec![0; 4_096];
                let mut writer = branch::Writer::new(&mut page, Seq::NONE, prefix, 0).expect("it is begun");
                for here in [first.to_vec(), [first, b"m"].concat(), [first, b"z"].concat()] {
                    let entry = branch::Entry { key: Part::whole(&here), child, summary: &[] };
                    writer.push(&entry).expect("a page holds it");
                }
                writer.finish();
                let over = Over::of(page.into(), &child).expect("a page of entries");
                let fence = [prefix, first].concat();
                assert!(over.fenced_by(&fence), "{fence:?}");
                // A byte more, and a byte fewer.
                assert!(!over.fenced_by(&[&fence[..], &[0]].concat()), "{fence:?} and a byte");
                if let Some((_, fewer)) = fence.split_last() {
                    assert!(!over.fenced_by(fewer), "{fence:?} but a byte");
                }
                // As long, and another byte at any one place: in the prefix, and in the separator.
                for at in 0..fence.len() {
                    let mut other = fence.clone();
                    other[at] ^= 1;
                    assert!(!over.fenced_by(&other), "{fence:?} but for byte {at}");
                    asked += 1;
                }
                // As long as the prefix alone, where the separator has bytes: the second entry's is not asked after.
                assert_eq!(over.fenced_by(prefix), first.is_empty(), "{fence:?}");
            }
        }
        assert!(asked > 150, "{asked}");
    }

    /// A branch page is held as its page only where it has an entry and none of its separators goes on elsewhere
    /// (W39): one of no entry, which no writer lays and a file made elsewhere could hold, has no entry for a key to
    /// be under, and a separator that goes on elsewhere is not whole where it lies.
    #[test]
    fn a_page_of_no_entry_or_with_a_separator_that_goes_on_elsewhere_is_not_held_as_its_page() {
        let limits = Limits::of(4096);
        let child = Child {
            page: PageNumber::new(9).expect("a page"),
            checksum: 0,
            stamp: Seq::NONE,
            interval: Seq::NONE,
            count: 1,
            hash: [0; 16],
        };
        let long = [b'g'; 1024];
        let elsewhere = Spill { page: PageNumber::new(7).expect("a page"), len: 900, hash: [1; 16], head: false };
        let goes_on = Part { here: &long[..limits.key], rest: Some(elsewhere) };
        let laid = |keys: &[Part<'_>]| -> Rc<[u8]> {
            let mut page = vec![0; 4096];
            let mut writer = branch::Writer::new(&mut page, Seq::NONE, &[], 0).expect("it is begun");
            for key in keys {
                writer.push(&branch::Entry { key: *key, child, summary: &[] }).expect("a page holds it");
            }
            writer.finish();
            page.into()
        };
        assert!(Over::of(laid(&[]), &child).is_none(), "a page of no entry");
        assert!(Over::of(laid(&[Part::whole(b""), goes_on]), &child).is_none(), "a separator that goes on elsewhere");
        let over = Over::of(laid(&[Part::whole(b""), Part::whole(b"m")]), &child).expect("a page of two entries");
        let mut ordered = 0;
        let mut under = |key: &[u8]| over.under(key, &mut ordered, &mut 0);
        assert_eq!((over.len(), under(b"a"), under(b"m"), under(b"z")), (2, 0, 1, 1));
        // Nor is one with an entry that is none: a page this store laid is believed well formed with no pass over it
        // (W26), so one rewritten beneath the store comes this far, and is left to whoever reads its entries to refuse.
        let whole = laid(&[Part::whole(b""), Part::whole(b"m")]);
        let slot = |nth: usize| usize::from(u16::from_le_bytes([whole[20 + 2 * nth], whole[21 + 2 * nth]]));
        let mut out_of_page = whole.to_vec();
        out_of_page[22..24].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(Over::of(out_of_page.into(), &child).is_none(), "a second entry that lies outside the page");
        for nth in 0..2 {
            let mut no_child = whole.to_vec();
            let page = slot(nth) + 3 + [0, 1][nth];
            assert_eq!(no_child[page..page + 6], [9, 0, 0, 0, 0, 0], "where entry {nth} names its child");
            no_child[page] = 0;
            assert!(Over::of(no_child.into(), &child).is_none(), "entry {nth} names the file's first page");
        }
    }

    /// A commit that changes one tree of a catalog of two levels or more reads no page of the catalog again to find
    /// what it stops using, and asks after the pages it read and no other (W38b, W39): the catalog's branches are held
    /// as their pages, and every leaf of the catalog it did not read is kept, and is there after commits more.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its catalog: see `three_levels`")]
    fn a_commit_asks_after_the_pages_of_the_catalog_it_read_and_no_other() {
        let named = |n: u32| [vec![b'n'; 600], n.to_be_bytes().to_vec()].concat();
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for name in 0..800_u32 {
            db.put(&named(name), b"k", b"v").expect("it is put");
        }
        db.commit().expect("it is committed");
        let (entries, level) = catalog_entries(&mut db);
        assert!(level >= 2 && entries.len() > 1, "a catalog of three levels or more");
        for round in 0..40_u32 {
            #[cfg(debug_assertions)]
            let read = db.left_read();
            let asked = db.asked_after();
            db.begin().expect("it begins");
            db.put(&named(round * 19), b"k", &round.to_be_bytes()).expect("it is put");
            db.commit().expect("it is committed");
            // The catalog's root, a branch under it and a leaf under that, and the tree's one leaf: each asked after
            // once as a page read, and under each that stands the one child read.
            let asked = db.asked_after() - asked;
            assert!(asked <= 12, "round {round}: {asked} pages asked after");
            #[cfg(debug_assertions)]
            assert_eq!(db.left_read().1, read.1, "round {round}: a page read again that nothing noted");
        }
        for name in 0..800_u32 {
            let value =
                if name % 19 == 0 && name / 19 < 40 { (name / 19).to_be_bytes().to_vec() } else { b"v".to_vec() };
            assert_eq!(db.get(At::Newest, &named(name), b"k"), Ok(Some(value)), "tree {name}");
        }
    }

    /// A page of the write's own under a branch in memory that has the page it was read from, a page of a commit
    /// before, is gone into as any page the write spilled is, and not passed over as one the branch's page names
    /// (W38b), of a branch held entry by entry and of one held as its page (W39). No write comes to have one: a page
    /// of a commit before names none of the write's, and a spill leaves no branch in memory. So one is made here by
    /// hand: the root as the write read it, kept from before the write spilled, with its first entry made the page
    /// the spill wrote of the branch under it. The commit keeps that page, and what the write put is under it.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_page_of_the_write_s_own_under_a_branch_that_has_its_page_is_reached_as_the_write_s_own() {
        fn tree(db: &mut Db<Memory>) -> &mut Tree {
            let write = db.write.as_mut().expect("a write is open");
            write.trees.get_mut(&b"t"[..]).and_then(Option::as_mut).expect("the write has the tree")
        }
        for as_its_page in [false, true] {
            let (mut db, _) = three_levels();
            db.begin().expect("it begins");
            assert_eq!(db.put(b"t", &7_u32.to_be_bytes(), &[8; 1000]), Ok(true));
            let seq = db.write.as_ref().expect("a write is open").seq;
            let Some(Node::Over(stood, read)) = tree(&mut db).root.clone() else { panic!("the root was read") };
            assert_eq!(stood.read().len(), 1, "with the one child the write went through");
            // The write spills, and its tree is a page of its own.
            db.set_bound(1);
            assert_eq!(db.put(b"t", &7_u32.to_be_bytes(), &[9; 1000]), Ok(true));
            db.set_bound(usize::MAX);
            let held = tree(&mut db);
            let (Some(Node::Page(spilled)), height) = (held.root.clone(), held.height) else {
                panic!("the write spilled")
            };
            let (under, _) = entries_of(&mut db, &spilled.child, height);
            let Node::Page(first) = &under[0].1 else { panic!("a branch read has pages under it") };
            assert_eq!(first.child.stamp, seq, "the branch the write changed under is a page of its own");
            let page = first.child.page.get();
            let mut over = Over::clone(&stood);
            *over.child_mut(0) = under[0].1.clone();
            let root = Node::Over(Rc::new(over), read);
            tree(&mut db).root = Some(if as_its_page { root } else { root.by_rows() });
            db.commit().expect("it is committed");
            let free = |(first, pages): (u64, u64)| (first..first + pages).contains(&page);
            assert!(!db.space.free().any(free), "page {page} is kept");
            assert_eq!(db.get(At::Newest, b"t", &7_u32.to_be_bytes()), Ok(Some(vec![9; 1000])));
        }
    }

    /// A root that gives way to its first child, which the write changed below, writes again what it changed and no
    /// more: that child was first, and its first separator, the root's fence, is as it was.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_root_that_gives_way_to_its_first_child_writes_again_only_what_was_changed() {
        let mut db = tall();
        let (entries, level) = root_entries(&mut db);
        let key = last_before(Some(&entries[1].0));
        let anew = written_anew(&mut db, |db| {
            assert_eq!(db.put(b"t", &key, &[8; 8]), Ok(true));
            let keys = (0..40_000).map(long).filter(|key| key[..] >= entries[1].0[..]);
            keys.for_each(|key| assert_eq!(db.delete(b"t", &key), Ok(true)));
        });
        assert_eq!(root_entries(&mut db).1, level - 1, "the root gave way");
        assert_eq!(anew, usize::from(level));
    }

    /// A branch whose first child comes to hold nothing, and all of whose children the write changed: the branch after
    /// that child, and every first branch under it, is written again to hold the fence.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_that_comes_first_among_children_all_changed_holds_the_fence() {
        let mut db = tall();
        let (root, _) = root_entries(&mut db);
        let (entries, _) = first_down(&mut db, 1);
        assert!(entries.len() > 2, "the branch is not left one child");
        let next = |nth: usize| entries.get(nth + 1).map_or(&root[1].0, |(separator, _)| separator);
        let changed: Vec<_> = (1..entries.len()).map(|nth| last_before(Some(next(nth)))).collect();
        db.begin().expect("it begins");
        let first = (0..40_000).map(long).take_while(|key| key[..] < entries[1].0[..]);
        first.for_each(|key| assert_eq!(db.delete(b"t", &key), Ok(true)));
        changed.iter().for_each(|key| assert_eq!(db.put(b"t", key, &[8; 8]), Ok(true)));
        db.commit().expect("it is committed");
        assert!(fenced_down(&mut db) >= 5);
    }

    /// A branch that was first, and is, is kept as it lies when a write changes only what is after it.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_branch_that_was_first_is_kept_as_it_lies() {
        let (mut db, _) = three_levels();
        let (entries, _) = root_entries(&mut db);
        let Node::Page(first) = &entries[0].1 else { panic!("a branch read has pages under it") };
        let page = first.page;
        db.begin().expect("it begins");
        db.put(b"t", &1999_u32.to_be_bytes(), b"changed").expect("it is put");
        db.commit().expect("it is committed");
        let (entries, _) = root_entries(&mut db);
        let Node::Page(first) = &entries[0].1 else { panic!("a branch read has pages under it") };
        assert_eq!(first.page, page);
    }

    /// A leaf that comes first once those before it hold nothing holds no fence, and is kept as it lies.
    #[test]
    fn a_leaf_that_comes_first_once_those_before_it_hold_nothing_is_kept_as_it_lies() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for key in 0..40_u32 {
            db.put(b"t", &key.to_be_bytes(), &[7; 1000]).expect("it is put");
        }
        db.commit().expect("it is committed");
        let (entries, level) = root_entries(&mut db);
        assert!(level == 1 && entries.len() > 2, "a tree of two levels");
        let Node::Page(second) = &entries[1].1 else { panic!("a branch read has pages under it") };
        let page = second.page;
        db.begin().expect("it begins");
        for key in (0..40_u32).map(u32::to_be_bytes).take_while(|key| key[..] < entries[1].0[..]) {
            assert_eq!(db.delete(b"t", &key), Ok(true));
        }
        db.commit().expect("it is committed");
        let (entries, _) = root_entries(&mut db);
        let Node::Page(first) = &entries[0].1 else { panic!("a branch read has pages under it") };
        assert_eq!(first.page, page);
    }

    /// The same, where the write spills what it has in memory after the deletes: what is spilled is a commit's pages.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_write_that_spills_writes_such_a_branch_with_its_parent_s_fence() {
        let (mut db, second) = three_levels();
        db.set_bound(1);
        db.begin().expect("it begins");
        delete_the_first(&mut db, &second);
        // Brought in past an eighth of the bound, with more than the bound in memory: the write spills.
        db.put(b"u", b"k", &[1; 5000]).expect("it is put");
        assert!(!db.write.as_ref().expect("it is open").spilled.is_empty(), "it spilled");
        db.commit().expect("it is committed");
        let root = root_entries(&mut db);
        assert!(fenced(&mut db, root));
    }

    /// The same, of the catalog: the trees under its root's first entry are taken away, a name at a time.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_catalog_whose_first_trees_are_taken_away_holds_its_fences() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("it begins");
        for name in 0..10_000_u32 {
            db.put(&name.to_be_bytes(), b"k", b"v").expect("it is put");
        }
        db.commit().expect("it is committed");
        let (entries, level) = catalog_entries(&mut db);
        assert!(level >= 2 && entries.len() > 2, "a catalog of three levels or more");
        db.begin().expect("it begins");
        for name in (0..10_000_u32).map(u32::to_be_bytes).take_while(|name| name[..] < entries[1].0[..]) {
            assert_eq!(db.drop_tree(&name), Ok(true));
        }
        db.commit().expect("it is committed");
        let root = catalog_entries(&mut db);
        assert!(fenced(&mut db, root));
    }

    /// What a leaf is said to take of a page is what it takes written: of rows of every length, the keys' shared
    /// prefix among them, past what a page holds of a key and of a value and short of it.
    #[test]
    fn a_leaf_weighs_what_it_takes_of_a_page() {
        const SIZE: usize = 4096;
        let limits = Limits::of(SIZE);
        let spill = |len: usize| Spill {
            page: PageNumber::new(9).expect("a page"),
            len: len as u64,
            hash: [1; 16],
            head: false,
        };
        assert_eq!(weight(&Node::Leaf(Rc::default(), Read::default()), SIZE, 0), 0, "nothing is not small");
        let lengths = [0, 1, 40, limits.key - 1, limits.key, limits.key + 1, limits.key + 900];
        let values = [0, 1, 300, limits.value - 1, limits.value, limits.value + 1, 9000];
        for shared in [0, 3, limits.prefix - 1, limits.prefix, limits.prefix + 20] {
            for (at, long) in lengths.into_iter().enumerate() {
                for count in 1..4_u8 {
                    let key = |n: u8| [vec![b's'; shared], vec![n + 1; long + 1]].concat();
                    let rows: Vec<_> =
                        (0..count).map(|n| (key(n), vec![7; values[(at + n as usize) % values.len()]])).collect();
                    let prefix =
                        if count == 1 { (shared + long + 1).min(limits.prefix) } else { shared.min(limits.prefix) };
                    let mut page = [0; SIZE];
                    let mut writer = leaf::Writer::new(&mut page, Seq::NONE, &rows[0].0[..prefix]).expect("it begins");
                    let whole = rows.iter().all(|(key, value)| {
                        let rest = &key[prefix..];
                        let key = match rest.len() > limits.key {
                            true => Part { here: &rest[..limits.key], rest: Some(spill(rest.len() - limits.key)) },
                            false => Part::whole(rest),
                        };
                        let value = match value.len() > limits.value {
                            true => Part { here: &[], rest: Some(spill(value.len())) },
                            false => Part::whole(value),
                        };
                        writer.push(&Cell { key, value }).is_ok()
                    });
                    // `PREFIX` and what is not room: what is written.
                    let took = SIZE - writer.room();
                    let rows = rows.into_iter().map(|(key, value)| (key, Value::brought(value.into()))).collect();
                    let node = Node::Leaf(Rc::new(rows), Read::default());
                    match whole {
                        true => assert_eq!(weight(&node, SIZE, 0), took, "{shared} shared, {long}, {count} rows"),
                        false => assert!(weight(&node, SIZE, 0) > SIZE, "{shared} shared, {long}, {count} rows"),
                    }
                }
            }
        }
    }

    /// The same of a branch: its separators, its summaries, and not the entries whose nodes hold nothing.
    #[test]
    fn a_branch_weighs_what_it_takes_of_a_page() {
        const SIZE: usize = 4096;
        let limits = Limits::of(SIZE);
        let spill = |len: usize| Spill {
            page: PageNumber::new(9).expect("a page"),
            len: len as u64,
            hash: [1; 16],
            head: false,
        };
        let child = Child {
            page: PageNumber::new(7).expect("a page"),
            checksum: 0,
            stamp: Seq::NONE,
            interval: Seq::NONE,
            count: 1,
            hash: [0; 16],
        };
        let empty = || Node::Leaf(Rc::default(), Read::default());
        for wide in [0, 8, catalog::SUMMARY] {
            for shared in [0, 5, limits.prefix + 3] {
                for long in [1, 60, limits.key, limits.key + 70] {
                    for emptied in [None, Some(0_u8), Some(1), Some(2)] {
                        let key = |n: u8| [vec![b's'; shared], vec![n + 1; long]].concat();
                        let entries: Vec<_> = (0..3_u8)
                            .map(|n| {
                                (
                                    Sep::Own(key(n)),
                                    if emptied == Some(n) { empty() } else { Node::Page(Under::new(child, &[])) },
                                )
                            })
                            .collect();
                        let left: Vec<_> = (0..3_u8).filter(|n| emptied != Some(*n)).map(key).collect();
                        let prefix = shared.min(limits.prefix);
                        let mut page = [0; SIZE];
                        let mut writer = branch::Writer::new(&mut page, Seq::NONE, &left[0][..prefix], wide as u8)
                            .expect("it begins");
                        for key in &left {
                            let rest = &key[prefix..];
                            let key = match rest.len() > limits.key {
                                true => Part { here: &rest[..limits.key], rest: Some(spill(rest.len() - limits.key)) },
                                false => Part::whole(rest),
                            };
                            writer.push(&branch::Entry { key, child, summary: &[0; 255][..wide] }).expect("it fits");
                        }
                        let node = Node::Branch(Rc::new(entries), Read::default());
                        assert_eq!(
                            weight(&node, SIZE, wide),
                            SIZE - writer.room(),
                            "{wide}, {shared} shared, {long}, {emptied:?}"
                        );
                    }
                }
            }
        }
        let all_empty =
            Node::Branch(Rc::new(vec![(Sep::Own(Vec::new()), empty()), (Sep::Own(vec![1]), empty())]), Read::default());
        assert_eq!(weight(&all_empty, SIZE, 0), 0);
        assert_eq!(weight(&Node::Page(Under::new(child, &[])), SIZE, 0), 0);
    }

    /// A leaf in memory counts its rows, a branch a page and what is in memory under it, and a page counts nothing.
    #[test]
    fn what_is_in_memory_is_rows_and_branches_and_no_page() {
        let child = Child {
            page: PageNumber::new(7).expect("a page"),
            checksum: 0,
            stamp: Seq::NONE,
            interval: Seq::NONE,
            count: 0,
            hash: [0; 16],
        };
        let page = Node::Page(Under::new(child, &[]));
        let leaf = |bytes: usize| {
            Node::Leaf(Rc::new(vec![(vec![0; 96], Value::Here(vec![1; bytes - 96].into()))]), Read::default())
        };
        let in_memory = |node: &Node| in_memory(node, 4096);
        assert_eq!(in_memory(&page), 0);
        assert_eq!((in_memory(&leaf(100)), in_memory(&leaf(50_000))), (100, 50_000));
        // A value that is not in memory is as much as says where it lies.
        let spill = Spill { page: PageNumber::new(9).expect("a page"), len: 50_000, hash: [1; 16], head: false };
        let there = Node::Leaf(Rc::new(vec![(vec![0; 96], Value::There(spill))]), Read::default());
        assert_eq!(in_memory(&there), 96 + Spill::BYTES);
        // A value appended to, none of it kept as pages, is its bytes and as much as says where it lies.
        let grown = Value::Grown(Rc::new(Grown::of(&[1; 5000])));
        let grown = Node::Leaf(Rc::new(vec![(vec![0; 96], grown)]), Read::default());
        assert_eq!(in_memory(&grown), 96 + Spill::BYTES + 5000);
        let branch = Node::Branch(
            Rc::new(vec![
                (Sep::Own(Vec::new()), leaf(100)),
                (Sep::Own(vec![1]), page.clone()),
                (Sep::Own(vec![2]), leaf(5000)),
            ]),
            Read::default(),
        );
        assert_eq!(in_memory(&branch), 4096 + 5100);
        let above =
            Node::Branch(Rc::new(vec![(Sep::Own(Vec::new()), branch), (Sep::Own(vec![3]), page)]), Read::default());
        assert_eq!(in_memory(&above), 2 * 4096 + 5100);
    }

    /// A database whose tree `t` holds each of `keys` under [`value_of`] it and `more` bytes after, committed: what
    /// is read of it is read from its pages.
    fn committed_with(keys: &[Bytes], more: usize) -> Db<Memory> {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        db.begin().expect("no write is open");
        for key in keys {
            db.put(b"t", key, &[value_of(key), vec![7; more]].concat()).expect("it is put");
        }
        db.commit().expect("it is committed");
        db
    }

    fn value_of(key: &[u8]) -> Bytes {
        Blake3::of(key).to_vec()
    }

    /// Each key is found, with what was put under it, and none beside it is: one byte shorter or longer, its last byte
    /// one less or one more, and, of the first and the last, every key it begins with.
    fn each_is_found_and_none_beside(db: &mut Db<Memory>, keys: &[Bytes], more: usize) {
        let held: BTreeSet<&Bytes> = keys.iter().collect();
        let ends = [&keys[0], &keys[keys.len() - 1]];
        for key in keys {
            let mut beside = vec![key.clone(), [key.as_slice(), &[0]].concat(), key[..key.len() - 1].to_vec()];
            for last in [key[key.len() - 1].wrapping_sub(1), key[key.len() - 1].wrapping_add(1)] {
                beside.push([&key[..key.len() - 1], &[last]].concat());
            }
            if ends.contains(&key) {
                beside.extend((0..key.len()).map(|len| key[..len].to_vec()));
            }
            for probe in beside {
                let expected = held.contains(&probe).then(|| [value_of(&probe), vec![7; more]].concat());
                assert_eq!(db.get(At::Newest, b"t", &probe), Ok(expected), "{probe:?}");
            }
        }
    }

    /// Keys that share a long prefix, which a leaf keeps once, are read from the page where they lie: a key the
    /// prefix begins with, or that leaves it before its end, is none of them.
    #[test]
    fn keys_that_share_a_prefix_are_searched_where_they_lie() {
        let head = b"a prefix every key of the leaf shares, kept once/";
        let keys: Vec<Bytes> = (0..300_u16).map(|n| [head.as_slice(), &n.to_be_bytes()].concat()).collect();
        let mut db = committed_with(&keys, 0);
        each_is_found_and_none_beside(&mut db, &keys, 0);
    }

    /// Keys longer than a cell holds, the same as far as the cell holds them and different only in what lies in pages
    /// of their own: each is found by what lies there, read only once all before it is the key's.
    #[test]
    fn keys_that_differ_only_past_what_a_cell_holds_are_searched_by_what_lies_elsewhere() {
        let limit = Limits::of(4096).key;
        let keys: Vec<Bytes> = (0..40_u8).map(|n| [vec![b'k'; limit + 10], vec![n; 20]].concat()).collect();
        let mut db = committed_with(&keys, 0);
        each_is_found_and_none_beside(&mut db, &keys, 0);
    }

    /// A tree three levels deep or more is searched a page at a time from its root: each key under the separator not
    /// past it, a separator that is the key included.
    #[test]
    #[cfg_attr(miri, ignore = "hours under Miri, for the size of its tree: see `three_levels`")]
    fn a_tree_of_several_levels_is_searched_a_page_at_a_time() {
        let keys: Vec<Bytes> = (0..5000_u64).map(|n| (n * 3).to_be_bytes().to_vec()).collect();
        let mut db = committed_with(&keys, 200);
        let newest = db.commits[db.commits.len() - 1];
        let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
        assert!(tree.height >= 3, "{}", tree.height);
        each_is_found_and_none_beside(&mut db, &keys, 200);
    }

    /// A file in memory that a case may change under the database.
    #[derive(Clone, Default)]
    struct Shared(Rc<core::cell::RefCell<Memory>>);

    impl File for Shared {
        fn len(&self) -> u64 {
            self.0.borrow().len()
        }

        fn copy_out(&self, at: u64, into: &mut [u8]) -> Result<(), Fault> {
            self.0.borrow().copy_out(at, into)
        }

        fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), Fault> {
            self.0.borrow_mut().write(at, bytes)
        }

        fn grow(&mut self, len: u64) -> Result<(), Fault> {
            self.0.borrow_mut().grow(len)
        }

        fn sync(&mut self) -> Result<(), Fault> {
            Ok(())
        }
    }

    /// A tree two levels deep, committed in a file a case may change: 80 short keys, some with values that lie
    /// elsewhere, and three keys longer than a cell holds. The file, the root, the leaves under it, and the keys.
    fn searched_tree() -> (Shared, Child, Vec<Child>, Vec<Bytes>) {
        let file = Shared::default();
        let mut db = Db::create(file.clone(), 4096, *b"a database's own").expect("it is made");
        let limit = Limits::of(4096).key;
        let mut keys: Vec<Bytes> = (0..80_u16).map(|n| [b"row/".as_slice(), &n.to_be_bytes()].concat()).collect();
        keys.extend((0..3_u8).map(|n| [b"row/9999".as_slice(), &vec![b'x'; limit], &[n]].concat()));
        db.begin().expect("no write is open");
        for (n, key) in keys.iter().enumerate() {
            let value = if n % 9 == 0 || n >= 80 { vec![n as u8; 3000] } else { vec![n as u8; 40] };
            db.put(b"t", key, &value).expect("it is put");
        }
        db.commit().expect("it is committed");
        let newest = db.commits[db.commits.len() - 1];
        let tree = db.committed(newest, b"t").expect("it is read").expect("it is there");
        let Some(Node::Page(root)) = tree.root else { panic!("a tree committed is a page") };
        assert_eq!(tree.height, 2);
        let (entries, _) = entries_of(&mut db, &root.child, 2);
        let leaves = entries.iter().map(|(_, node)| match node {
            Node::Page(under) => under.child,
            _ => panic!("a child read from a page is a page"),
        });
        (file, root.child, leaves.collect(), keys)
    }

    /// Every bit of a branch and of two leaves flipped in turn, one with keys and values that lie elsewhere, each page
    /// sealed again so that the store believes it: a key searched for in the page's bytes is found, not found or
    /// refused exactly as it is when the page is turned into rows, and never answered from bytes those refuse. Under
    /// Miri, where the 98,304 flips ran past four hours, every 509th bit: each of the three pages' paths, which is what
    /// Miri looks at, at 65 bits spread over its bytes.
    #[test]
    fn a_page_searched_in_its_bytes_answers_and_refuses_as_its_rows_do() {
        let (file, root, leaves, keys) = searched_tree();
        let mut probes: Vec<Bytes> = keys.iter().step_by(7).cloned().collect();
        probes.extend(keys[80..].iter().cloned());
        probes.extend([b"".to_vec(), b"row/".to_vec(), b"row/0040\0".to_vec(), b"zzz".to_vec()]);
        let (mut answered, mut refused) = (0, 0);
        // A refusal may poison the store it was made by: each way of reading has a database of its own, opened again
        // once it is poisoned.
        let opened = || Db::open(file.clone()).expect("it is opened");
        let (mut by_rows, mut by_search) = (opened(), opened());
        for (child, level) in [(root, 2), (leaves[leaves.len() / 2], 1), (leaves[leaves.len() - 1], 1)] {
            let at = child.page.get() * 4096;
            let mut original = vec![0; 4096];
            file.copy_out(at, &mut original).expect("it is read");
            let every = if cfg!(miri) { 509 } else { 1 };
            for (nth, flip) in (0..4096 * 8).step_by(every).map(|bit| (bit / 8, 1_u8 << (bit % 8))) {
                let mut page = original.clone();
                page[nth] ^= flip;
                let (Ok(checksum), Ok(header)) = (page::seal(&mut page), page::Header::read(&page)) else { continue };
                file.0.borrow_mut().write(at, &page).expect("it is written");
                by_rows.forget();
                by_search.forget();
                let changed = Child { checksum, stamp: header.stamp, ..child };
                for probe in &probes {
                    let rows = by_rows.load(&changed, level).and_then(|node| by_rows.get_in(&node, level, probe));
                    let searched = by_search.get_on_page(&changed, level, probe);
                    assert_eq!(searched, rows, "byte {nth}, bit {flip:#x}, level {level}, {probe:?}");
                    (answered, refused) = if rows.is_ok() { (answered + 1, refused) } else { (answered, refused + 1) };
                    if by_rows.store.is_poisoned() {
                        by_rows = opened();
                    }
                    if by_search.store.is_poisoned() {
                        by_search = opened();
                    }
                }
            }
            file.0.borrow_mut().write(at, &original).expect("it is written");
        }
        let least = if cfg!(miri) { 10 } else { 1000 };
        assert!(answered > least && refused > least, "{answered} answered, {refused} refused");
    }

    /// Pages written by hand, each sealed: keys said twice, separators said twice, a separator and a leaf's one key
    /// whose rest does not hold its hash, a fence past the separator after it, a key held whole that is all of the
    /// next key's cell, two keys that lie in part elsewhere whose cells are in order and whose rests are not, and a
    /// leaf's one cell whose key's rest does not hold its hash and whose value lies past the file. A key searched for
    /// in each is found, not found or refused exactly as when the page is turned into rows: the first four and the
    /// last refused, the last as its value is, which is held before its key; the other three answered.
    #[test]
    fn a_page_written_by_hand_is_searched_as_its_rows_are() {
        let (file, _, leaves, _) = searched_tree();
        let limit = Limits::of(4096).key;
        let full = vec![b'k'; limit];
        let mut next = file.len() / 4096;
        let mut place = |bytes: &[u8]| {
            let page = PageNumber::new(next).expect("past the header");
            file.0.borrow_mut().grow((next + 1) * 4096).expect("it grows");
            file.0.borrow_mut().write(next * 4096, bytes).expect("it is written");
            next += 1;
            page
        };
        // What a key of `full` goes on with, in a page of its own, zeros past it.
        let z =
            Spill { len: 1, page: place(&[b"z".as_slice(), &[0; 4095]].concat()), hash: Blake3::of(b"z"), head: false };
        let stamp = Seq::new(1, 1);
        let leaf = |cells: &[Cell<'_>]| {
            let mut bytes = vec![0; 4096];
            let mut writer = leaf::Writer::new(&mut bytes, stamp, b"").expect("it begins");
            cells.iter().for_each(|cell| writer.push(cell).expect("it is held"));
            writer.finish();
            bytes
        };
        let branch = |separators: &[Part<'_>]| {
            let mut bytes = vec![0; 4096];
            let mut writer = branch::Writer::new(&mut bytes, stamp, b"", 0).expect("it begins");
            for (nth, key) in separators.iter().enumerate() {
                let entry = branch::Entry { key: *key, child: leaves[nth % leaves.len()], summary: &[] };
                writer.push(&entry).expect("it is held");
            }
            writer.finish();
            bytes
        };
        let value = Part::whole(b"v");
        let a =
            Spill { len: 1, page: place(&[b"a".as_slice(), &[0; 4095]].concat()), hash: Blake3::of(b"a"), head: false };
        let after = [&full[..limit - 1], b"l"].concat();
        let bad = Spill { hash: [0; 16], ..z };
        let far = PageNumber::new(1 << 30).expect("past the header");
        let len = Limits::of(4096).value as u64 + 1;
        let past = Part { here: b"", rest: Some(Spill { len, page: far, hash: [0; 16], head: false }) };
        let pages = [
            (1, leaf(&[Cell { key: Part::whole(b"a"), value }, Cell { key: Part::whole(b"a"), value }]), false, None),
            (2, branch(&[Part::whole(b""), Part::whole(b"m"), Part::whole(b"m")]), false, None),
            (2, branch(&[Part::whole(b""), Part { here: &full, rest: Some(bad) }]), false, None),
            (1, leaf(&[Cell { key: Part { here: &full, rest: Some(bad) }, value }]), false, None),
            (2, branch(&[Part::whole(b"z"), Part::whole(b"m"), Part::whole(b"q")]), true, None),
            (
                1,
                leaf(&[
                    Cell { key: Part::whole(&full), value },
                    Cell { key: Part { here: &full, rest: Some(z) }, value },
                ]),
                true,
                None,
            ),
            (
                1,
                leaf(&[
                    Cell { key: Part { here: &full, rest: Some(z) }, value },
                    Cell { key: Part { here: &after, rest: Some(a) }, value },
                ]),
                true,
                None,
            ),
            (1, leaf(&[Cell { key: Part { here: &full, rest: Some(bad) }, value: past }]), false, Some(far)),
        ];
        let written: Vec<_> =
            pages.iter().map(|(level, bytes, answers, past)| (place(bytes), *level, bytes, *answers, *past)).collect();
        let opened = || Db::open(file.clone()).expect("it is opened");
        let probes =
            [b"".to_vec(), b"a".to_vec(), b"m".to_vec(), b"n".to_vec(), b"r".to_vec(), b"zz".to_vec(), full.clone()];
        let probes = probes.into_iter().chain([
            [full.as_slice(), b"z"].concat(),
            [full.as_slice(), b"y"].concat(),
            [after.as_slice(), b"a"].concat(),
        ]);
        for probe in probes {
            for (page, level, bytes, answers, past) in &written {
                let header = page::Header::read(bytes).expect("it has one");
                let child = Child {
                    page: *page,
                    checksum: page::checksum(bytes).expect("it is sealed"),
                    stamp: header.stamp,
                    ..leaves[0]
                };
                let (mut by_rows, mut by_search) = (opened(), opened());
                let rows = by_rows.load(&child, *level).and_then(|node| by_rows.get_in(&node, *level, &probe));
                let searched = by_search.get_on_page(&child, *level, &probe);
                assert_eq!(searched, rows, "page {}, {probe:?}", page.get());
                assert_eq!(rows.is_ok(), *answers, "page {}, {probe:?}: {rows:?}", page.get());
                if let Some(past) = past {
                    assert_eq!(
                        rows,
                        Err(Error::Store(store::Error::NoSuchPage(*past))),
                        "page {}, {probe:?}",
                        page.get()
                    );
                }
            }
        }
    }

    /// A leaf the format reads and the writer never lays, one under less prefix than its keys share, is changed by a
    /// write that holds leaves as bytes on the path of rows, and what the write comes to is what a reference holds:
    /// over drawn commits of puts, puts over, deletes, a value longer than a cell and a range taken out, every key read
    /// back as the reference has it and the file verifying. Only the leaves laid otherwise are loaded as rows, and
    /// none written since is.
    #[cfg(debug_assertions)] // `by_rows` is a build with checks'.
    #[test]
    fn a_leaf_laid_otherwise_is_changed_as_rows() {
        let mut db = Db::create(Memory::default(), 4096, *b"a database's own").expect("it is made");
        let key = |n: u64| alloc::format!("row/{n:03}").into_bytes();
        let mut reference = BTreeMap::new();
        db.lay_otherwise = true;
        db.by_rows = true;
        db.begin().expect("no write is open");
        for n in 0..40 {
            db.put(b"t", &key(n), &[n as u8; 20]).expect("it is put");
            reference.insert(key(n), alloc::vec![n as u8; 20]);
        }
        db.commit().expect("it is committed");
        (db.lay_otherwise, db.by_rows) = (false, false);
        // The file holds a whole leaf of the rows that is not laid as the writer lays them.
        let file = &db.store().file().0;
        let otherwise = file
            .chunks(4096)
            .filter_map(|page| Leaf::whole(page).ok())
            .filter(|leaf| !leaf.laid() && leaf.len() == 40 && leaf.prefix() == b"row/")
            .count();
        assert_eq!(otherwise, 1, "a leaf of the rows laid under less prefix than its keys share");
        let mut draw = 0x2545_f491_4f6c_dd1d_u64;
        let mut below = |below: u64| {
            draw = draw.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
            (draw >> 33) % below
        };
        let mut loaded = 0;
        for commit in 1..=30u64 {
            db.begin().expect("no write is open");
            for _ in 0..1 + below(20) {
                let n = below(60);
                match below(10) {
                    0..5 => {
                        let value = alloc::vec![commit as u8; 1 + below(40) as usize];
                        db.put(b"t", &key(n), &value).expect("it is put");
                        reference.insert(key(n), value);
                    }
                    5 => {
                        let value = alloc::vec![commit as u8; 3_000];
                        db.put(b"t", &key(n), &value).expect("it is put");
                        reference.insert(key(n), value);
                    }
                    6..9 => {
                        db.delete(b"t", &key(n)).expect("it is deleted");
                        reference.remove(&key(n));
                    }
                    _ => {
                        let range = (Bound::Included(key(n)), Bound::Excluded(key(n + below(8))));
                        db.delete_range(b"t", &range).expect("it is taken out");
                        reference.retain(|row, _| !range.contains(row));
                    }
                }
            }
            db.commit().expect("it is committed");
            for n in 0..60 {
                assert_eq!(db.get(At::Newest, b"t", &key(n)), Ok(reference.get(&key(n)).cloned()), "commit {commit}");
            }
            assert_eq!(db.verify(Seq::NONE), Ok(()), "commit {commit}");
            if commit == 1 {
                loaded = db.changed_as_rows;
                assert!(loaded >= 1, "the leaf laid otherwise was not changed as rows");
            }
        }
        assert_eq!(db.changed_as_rows, loaded, "a leaf written by the writer was changed as rows");
    }
    /// The entry a key is under is found by halving. A branch's separators are in order, so of the entries after
    /// the first no more are asked of than their count has bits; asked one after another from the first, as many are
    /// as lie before the key's, which under a branch of a 4 KiB page is some thirty-five of seventy.
    #[test]
    fn the_entry_a_key_is_under_is_found_by_halving() {
        let leaf = || Node::Leaf(Rc::new(Vec::new()), Read::default());
        for count in 0..=140_u16 {
            // The first entry's separator is the branch's fence, which no key is held to: here it is past every key.
            let entries: Vec<(Sep, Node)> = (0..count)
                .map(|nth| (Sep::Own(if nth == 0 { vec![0xFF; 3] } else { (nth * 2).to_be_bytes().to_vec() }), leaf()))
                .collect();
            let after = usize::from(count).saturating_sub(1);
            let bits = (usize::BITS - after.leading_zeros()) as usize;
            for key in 0..=count * 2 + 1 {
                let key = key.to_be_bytes();
                let mut asked = 0;
                let under = Db::<Memory>::under_by(&entries, |separator| {
                    asked += 1;
                    separator <= &key[..]
                });
                let last = (1..usize::from(count)).rev().find(|nth| entries[*nth].0.as_slice() <= &key[..]);
                assert_eq!(under, last.unwrap_or(0), "of {count} entries, the key {key:?}");
                assert_eq!(Db::<Memory>::under(&entries, &key), under, "of {count} entries, the key {key:?}");
                assert!(asked <= bits, "of {count} entries, {asked} separators were asked of for the key {key:?}");
            }
        }
    }

    fn child_at(page: u64) -> Child {
        Child {
            page: PageNumber::new(page).expect("a page"),
            checksum: 0,
            stamp: Seq::new(1, 1),
            interval: Seq::new(1, 1),
            count: 1,
            hash: [0; 16],
        }
    }

    /// A value too short for a field its tree keeps a summary of is refused, wherever the field ends past it, and is not
    /// cut past its end: a file's catalog can say another layout than its tree was written under.
    #[test]
    fn a_value_too_short_for_its_tree_s_fields_has_no_summary() {
        let field = |at, width| Some(catalog::Field { at, width });
        let layout = Layout { sum: field(0, 4), least_and_greatest: field(4, 8) };
        for len in 0..12 {
            assert_eq!(Summary::of(layout, &vec![1; len]).err(), Some(Malformed::Reserved), "{len} bytes");
        }
        assert_eq!(Summary::of(layout, &[1; 12]).map(|summary| summary.sum), Ok(0x0101_0101));
        assert!(Summary::of(Layout::default(), &[]).is_ok(), "a tree that keeps none asks for none");
    }

    /// Entries out of order are refused, and no branch is written of them: cut at the first's prefix and the last's, one
    /// between may be shorter. Counted and written alike.
    #[test]
    fn a_branch_is_not_written_of_separators_out_of_order() {
        let mut db = Db::create(Memory::default(), 4096, [1; 16]).expect("an empty file takes a database");
        db.begin().expect("no write is open");
        let of = |keys: &[&[u8]]| -> Vec<(Bytes, Under)> {
            keys.iter().map(|key| (key.to_vec(), Under::new(child_at(2), &[]))).collect()
        };
        for counting in [true, false] {
            for keys in [&[&b"same1"[..], b"s", b"same2"][..], &[b"b", b"a"], &[b"a", b"a"]] {
                db.plan = Plan { counting, ..Plan::default() };
                let refused = db.write_branches(&of(keys), Seq::new(1, 1), Layout::default(), false);
                assert_eq!(refused.err(), Some(Error::NotTheTree(Malformed::Reserved)), "{keys:?}");
            }
        }
        db.plan = Plan { counting: true, ..Plan::default() };
        let written = db.write_branches(&of(&[b"a", b"b"]), Seq::new(1, 1), Layout::default(), false);
        assert_eq!(written.map(|written| written.len()), Ok(1));
    }

    /// Two nodes are joined only where the first ends before the second begins.
    #[test]
    fn two_nodes_that_do_not_meet_in_order_are_not_joined() {
        let leaf = |keys: &[&[u8]]| {
            let rows = keys.iter().map(|key| (key.to_vec(), Value::Here(b"value"[..].into()))).collect();
            Node::Leaf(Rc::new(rows), Read::default())
        };
        let branch = |keys: &[&[u8]]| {
            let under = |key: &&[u8]| (Sep::Own(key.to_vec()), Node::Page(Under::new(child_at(2), &[])));
            Node::Branch(Rc::new(keys.iter().map(under).collect()), Read::default())
        };
        let meet = |one, other, separator: &[u8]| Db::<Memory>::meet_in_order(&[one, other], separator);
        let refused = Err(Error::NotTheTree(Malformed::Reserved));
        assert_eq!(meet(leaf(&[b"a", b"b"]), leaf(&[b"c"]), b"c"), Ok(()));
        assert_eq!(meet(leaf(&[]), leaf(&[b"c"]), b"c"), Ok(()));
        assert_eq!(meet(leaf(&[b"c"]), leaf(&[]), b"c"), Ok(()));
        assert_eq!(meet(leaf(&[b"a", b"c"]), leaf(&[b"c"]), b"c"), refused);
        assert_eq!(meet(leaf(&[b"a", b"d"]), leaf(&[b"c"]), b"c"), refused);
        // A branch's first separator is its fence, and the one its parent has takes its place.
        assert_eq!(meet(branch(&[b"a", b"b"]), branch(&[b"", b"d"]), b"c"), Ok(()));
        assert_eq!(meet(branch(&[b"a"]), branch(&[b""]), b"c"), Ok(()));
        assert_eq!(meet(branch(&[b"a", b"c"]), branch(&[b"", b"d"]), b"c"), refused);
        assert_eq!(meet(branch(&[b"a", b"b"]), branch(&[b"", b"c"]), b"c"), refused);
        assert_eq!(meet(branch(&[b"a", b"b"]), branch(&[b"", b"b"]), b"c"), refused);
    }

    /// A value whose head lists more pages than the file has is refused before anything is made to hold it, though each of
    /// its runs lies within the file: a head has room for hundreds of runs, and each could be forged to be all of it.
    #[test]
    fn a_value_in_runs_longer_together_than_the_file_is_refused() {
        let mut db = Db::create(Memory::default(), 4096, [1; 16]).expect("an empty file takes a database");
        let pages = db.store.file().len() / 4096;
        db.store_mut().given_out(pages).expect("a commit says so");
        let at = PageNumber::new(1).expect("a page");
        for (runs, holds) in [(vec![pages - 1], true), (vec![pages - 1, 1], true), (vec![pages - 1, 2], false)] {
            let runs: Vec<Run> = runs.into_iter().map(|pages| Run { page: at, pages }).collect();
            let len = runs.iter().map(|run| run.pages).sum::<u64>() * 4096;
            let stack = vec![[0; 32]; hardwood_format::head::chunks_before_the_last(len).count_ones() as usize];
            let mut page = vec![0; 4096];
            hardwood_format::head::write(&mut page, Seq::new(1, 1), len, [7; 16], &runs, &stack).expect("a head");
            db.store_mut().write(at, &page).expect("it was given out");
            let extents = db.extents(&Spill { len, page: at, hash: [7; 16], head: true });
            match holds {
                true => assert_eq!(extents.map(|extents| extents.len()), Ok(runs.len() + 1)),
                false => assert_eq!(extents, Err(Error::NotTheTree(Malformed::Reserved))),
            }
        }
    }
}
