//! A leaf a write changes, held as its page's bytes (W5; design.md, "A leaf a write changes is its page's bytes").
//!
//! The write holds the page the store read, by a count of references, and copies it when it first changes it, so a
//! savepoint shares it as it shares any node and a change made after the mark copies it again. A change is made where
//! the leaf lies ([`leaf::Changing`]) where the prefix stands and the cells fit; where the prefix changes, the leaf
//! is laid again by the writer. Each leaves the bytes the writer lays for the cells the leaf then has, so the commit
//! writes them as they are, under its stamp and sum.
//!
//! A leaf whose cells no longer fit a page is held as a run of buffers, each no longer than a page and laid as the
//! writer lays one, under a prefix of its own: a buffer that no longer fits is cut in memory as the commit cuts a
//! leaf, its last two evened, and a change moves at most a buffer. The run is cut once, when the commit writes it,
//! over all its rows.
//!
//! The rest of a long key stays where it lies while the prefix stands: a put over the key keeps its cell's spill, and
//! a buffer laid again keeps it where the rest begins where it began. The buffer holds the rest's bytes beside it, by
//! the hash its spill says, so the key is whole for a search. A long key put with no place yet for its rest is laid
//! with a stand-in, as a value is, and the commit writes over it where it places the rest.
//!
//! A value with no place yet, one put longer than a cell holds or one appended to, is held beside the buffer, under
//! its count of references, and its cell is laid with a stand-in spill: a spill is of one size, so every other byte
//! of the leaf is already what it will be, and the commit writes over the stand-in where it places the value. A cell
//! is a stand-in where its value lies elsewhere and its key is one the buffer holds a value for; a page read holds
//! none, so no bytes of the file are taken for one.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::store::Rooms;

use hardwood_format::leaf::{Changing, Refused, Writer};

/// One page of a leaf held as bytes: the bytes the writer lays for its cells, none of whose keys goes on elsewhere and
/// every value of which is in its cell, lies in pages of its own, or is held beside it until the commit places it.
#[derive(Clone, Debug)]
pub(super) struct Buffer {
    page: Rc<[u8]>,
    /// The values with no place yet, by their keys: each named by the one cell of that key, whose spill stands in.
    held: Rc<BTreeMap<Bytes, Value>>,
    /// The rests of its long keys, by the hash of each: what a cell's spill says of its key, where it lies or where
    /// it is to.
    rests: Rc<BTreeMap<[u8; 16], Bytes>>,
    /// The long keys whose rests have no place yet: each cell of one has a stand-in, as a value held has.
    placing: Rc<BTreeSet<Bytes>>,
    /// How many of its cells were read, in a build with checks: what [`Db::cells_read`] counts from.
    reads: Reads,
    /// Whether a change took a value that lay elsewhere out of it since it was laid or read (W29): its page may then
    /// have none elsewhere and not say so, and it is settled as it is written. Of any other, what the page says of
    /// its values is so.
    took: bool,
    /// What settling its page found since its last change, where it was settled: whether every value of it is here.
    /// A commit builds what it writes more than once, counting and then writing, and settles a page once.
    settled: core::cell::Cell<Option<bool>>,
    /// Where its page's room goes when it is held no longer (W48), of a page read into a room taken there: the
    /// next write reads a page into it. None, of a page laid in memory, whose room was asked for.
    rooms: Option<Rc<Rooms>>,
}

impl Drop for Buffer {
    /// Its page's room is given back, to be a page's again: kept only if this was the last to hold the page, a
    /// copy made after a savepoint holding the same one.
    fn drop(&mut self) {
        if let Some(rooms) = self.rooms.take() {
            let page = core::mem::replace(&mut self.page, rooms.none());
            rooms.give(page);
        }
    }
}

/// A count a build with checks keeps and no other does.
#[derive(Clone, Debug, Default)]
struct Reads(#[cfg(debug_assertions)] core::cell::Cell<u64>);

impl Reads {
    fn one(&self) {
        #[cfg(debug_assertions)]
        self.0.set(self.0.get() + 1);
    }

    fn many(&self, count: usize) {
        #[cfg(debug_assertions)]
        self.0.set(self.0.get() + count as u64);
        #[cfg(not(debug_assertions))]
        let _ = count;
    }

    fn so_far(&self) -> u64 {
        #[cfg(debug_assertions)]
        return self.0.get();
        #[cfg(not(debug_assertions))]
        0
    }
}

/// The spill a cell is laid with for the rest of a key that has no place yet: of the rest's length and hash, as its
/// spill will be, in no page.
fn rest_stands_in(rest: &[u8]) -> Spill {
    let page = PageNumber::new(1).expect("one is a page number");
    Spill { len: rest.len() as u64, page, hash: Blake3::of(rest), head: false }
}

/// The spill a cell is laid with for a value that has no place yet: of the value's length, as its spill will be, in
/// no page, and with a head if it is one appended to, which is placed with one.
fn stand_in(value: &Value) -> Spill {
    let page = PageNumber::new(1).expect("one is a page number");
    Spill { len: value.len(), page, hash: [0; 16], head: matches!(value, Value::Grown(_)) }
}

/// Whether a value has no place yet: put longer than a cell holds, or appended to.
fn waits(value: &Value, limits: Limits) -> bool {
    match value {
        Value::Here(bytes) | Value::Hashed(bytes, _) => bytes.len() > limits.value,
        Value::There(_) => false,
        Value::Grown(_) => true,
    }
}

/// A leaf a write changes, held as a run of buffers in the order of their keys: one, unless its cells no longer fit
/// a page. None is empty but the only one.
#[derive(Clone, Debug)]
pub(super) struct Laid {
    run: Vec<Buffer>,
    /// What its rows hash to, summed ([`Value::lift`]): as its parent said it was read, moved by each change.
    hash: u128,
}

/// A value of a leaf held as bytes, as a walk is given it (W45): its bytes where they lie, in its cell or held beside
/// the leaf; or one held beside it that is not its bytes; or where it lies in pages of its own.
pub(super) enum Lies<'a> {
    Here(&'a [u8]),
    Held(&'a Value),
    There(Spill),
}

/// What a walk of a leaf held as bytes gives each row to, its key and its value: whether it wants more, or a refusal.
pub(super) type Given<'a, E> = dyn FnMut(&[u8], Lies<'_>) -> Result<bool, E> + 'a;

/// Where a key is in a leaf held as bytes, or would go: its buffer, and where in it as `binary_search` gives it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Place {
    buffer: usize,
    at: Result<usize, usize>,
}

impl Place {
    /// Whether the key is there.
    pub(super) fn found(&self) -> bool {
        self.at.is_ok()
    }
}

/// What a change tried where a buffer lies came to.
enum Tried {
    /// Made, moving so many bytes.
    Made(usize),
    /// The cells it would have do not fit it, or take another prefix: it is to be laid again.
    LayAgain,
    /// It is not one a leaf holds.
    ByRows,
}

/// A change made of rows held in order: `value` under `key`, at `at` as `binary_search` gives it, or the key out.
fn changed(rows: &mut Vec<Row>, key: &[u8], at: Result<usize, usize>, value: Option<&Value>) {
    match (at, value) {
        (Ok(nth), Some(value)) => rows[nth].1 = value.clone(),
        (Ok(nth), None) => drop(rows.remove(nth)),
        (Err(nth), Some(value)) => rows.insert(nth, (key.to_vec(), value.clone())),
        (Err(_), None) => {}
    }
}

impl Buffer {
    /// A leaf's page as it was read, laid as the writer lays it, with the rests of its long keys as they were read,
    /// each held to the hash its spill says. The page's room was taken from `rooms` and is given back there.
    pub(super) fn of(page: Rc<[u8]>, rests: BTreeMap<[u8; 16], Bytes>, rooms: &Rc<Rooms>) -> Buffer {
        debug_assert!(
            Leaf::open(&page).is_ok_and(|leaf| leaf.laid()),
            "a leaf held laid is laid as the writer lays it"
        );
        debug_assert!(
            Leaf::open(&page).is_ok_and(|leaf| {
                leaf.every_value_here() || leaf.cells().any(|cell| cell.is_ok_and(|cell| cell.value.rest.is_some()))
            }),
            "a leaf held laid that does not say every value of it is here has one elsewhere (W29)"
        );
        Buffer {
            page,
            held: Rc::default(),
            rests: Rc::new(rests),
            placing: Rc::default(),
            reads: Reads::default(),
            took: false,
            settled: core::cell::Cell::default(),
            rooms: Some(Rc::clone(rooms)),
        }
    }

    /// The page the writer lays for `rows` in a page of `size`, if they fit one: every value in its cell or where it
    /// lies, or with a stand-in; and every long key's rest with a stand-in.
    pub(super) fn lay(rows: &[Row], size: usize) -> Option<Buffer> {
        Self::lay_keeping(rows, size, &BTreeMap::new())
    }

    /// [`Buffer::lay`], keeping a long key's rest where it lies, `kept` by its key, where it begins where it began.
    pub(super) fn lay_keeping(rows: &[Row], size: usize, kept: &BTreeMap<Bytes, (usize, Spill)>) -> Option<Buffer> {
        let limits = Limits::of(size);
        let prefix = match (rows.first(), rows.last()) {
            (Some((first, _)), Some((last, _))) => common(first, last).min(limits.prefix),
            _ => 0,
        };
        let mut page = vec![0; size];
        let mut writer =
            Writer::new(&mut page, Seq::new(0, 0), rows.first().map_or(&[][..], |(key, _)| &key[..prefix]))
                .expect("a prefix no longer than one may be, in a page");
        let (mut held, mut rests, mut placing) = (BTreeMap::new(), BTreeMap::new(), BTreeSet::new());
        for (key, value) in rows {
            let ends = prefix + limits.key;
            let key_part = match key.len() > ends {
                false => Part::whole(&key[prefix..]),
                true => {
                    let rest = match kept.get(key) {
                        Some((began, spill)) if *began == ends => *spill,
                        _ => {
                            placing.insert(key.clone());
                            rest_stands_in(&key[ends..])
                        }
                    };
                    rests.entry(rest.hash).or_insert_with(|| key[ends..].to_vec());
                    Part { here: &key[prefix..ends], rest: Some(rest) }
                }
            };
            let cell = Cell { key: key_part, value: Self::value_part(value, limits) };
            writer.push(&cell).ok()?;
            if waits(value, limits) {
                held.insert(key.clone(), value.clone());
            }
        }
        // No sum is taken of it (W35): the commit that writes it seals a copy under its own stamp, and until then a
        // change made where it lies would leave one stale. Its header is written, and its sum's place says none.
        writer.finish_by(|_, _| 0);
        Some(Buffer {
            page: page.into(),
            held: Rc::new(held),
            rests: Rc::new(rests),
            placing: Rc::new(placing),
            reads: Reads::default(),
            took: false,
            settled: core::cell::Cell::default(),
            rooms: None,
        })
    }

    /// Its long keys whose rests lie where they lie, by key: where the rest begins in the key, and its spill.
    pub(super) fn kept(&self) -> BTreeMap<Bytes, (usize, Spill)> {
        let ends = self.leaf().prefix().len() + Limits::of(self.page.len()).key;
        let long = (0..self.long_keyed()).filter_map(|nth| self.cell(nth).key.rest.map(|spill| (nth, spill)));
        long.filter(|(nth, _)| !self.rest_waits(*nth)).map(|(nth, spill)| (self.key(nth), (ends, spill))).collect()
    }

    /// The rests of its long keys that lie where they lie.
    pub(super) fn rests_lying(&self) -> impl Iterator<Item = Spill> + '_ {
        (0..self.long_keyed()).filter(|nth| !self.rest_waits(*nth)).filter_map(|nth| self.cell(nth).key.rest)
    }

    /// Whether a key of it goes on elsewhere.
    pub(super) fn has_long_keys(&self) -> bool {
        !self.rests.is_empty()
    }

    /// How many of its cells to look through for a key that goes on elsewhere: none where it holds no rest, every
    /// long key's rest being held ([`Buffer::names_what_it_holds`]), and so no cell is read (W18).
    fn long_keyed(&self) -> usize {
        if self.has_long_keys() { self.len() } else { 0 }
    }

    /// Whether the `nth` cell's key goes on elsewhere with a stand-in for where.
    fn rest_waits(&self, nth: usize) -> bool {
        !self.placing.is_empty() && self.cell(nth).key.rest.is_some() && self.placing.contains(&self.key(nth))
    }

    /// What of a value a cell has: its bytes, where it lies, or a stand-in for where it will.
    fn value_part(value: &Value, limits: Limits) -> Part<'_> {
        match value {
            Value::Here(bytes) | Value::Hashed(bytes, _) if bytes.len() <= limits.value => Part::whole(bytes),
            Value::There(spill) => Part { here: &[], rest: Some(*spill) },
            Value::Here(_) | Value::Hashed(..) | Value::Grown(_) => Part { here: &[], rest: Some(stand_in(value)) },
        }
    }

    /// The value held for the `nth` cell, if its spill stands in for one.
    fn held(&self, nth: usize) -> Option<&Value> {
        if self.held.is_empty() || self.cell(nth).value.rest.is_none() {
            return None;
        }
        self.held.get(&self.key(nth))
    }

    /// What it holds in memory: its page, its values with no place yet, and its long keys' rests.
    fn bytes(&self) -> usize {
        let held = self.held.iter().map(|(key, value)| key.len() + value.in_memory()).sum::<usize>();
        let placing = self.placing.iter().map(Vec::len).sum::<usize>();
        self.page.len() + held + self.rests.values().map(Vec::len).sum::<usize>() + placing
    }

    /// Whether every value it holds is named by exactly one cell of it, a cell of its key whose value lies elsewhere;
    /// every rest it holds by one cell or more, of whose keys it is the rest, as every long key's rest is held; and
    /// every long key it says has no place yet for its rest is one of its cells'.
    pub(super) fn names_what_it_holds(&self) -> bool {
        let standing = (0..self.len()).filter(|nth| self.held(*nth).is_some()).count();
        let limits = Limits::of(self.page.len());
        let mut named = BTreeSet::new();
        for nth in 0..self.len() {
            if let Some(spill) = self.cell(nth).key.rest {
                let rest = self.rests.get(&spill.hash);
                let key = self.key(nth);
                let ends = self.leaf().prefix().len() + limits.key;
                if rest.is_none_or(|rest| spill.len != rest.len() as u64 || key.get(ends..) != Some(&rest[..])) {
                    return false;
                }
                named.insert(spill.hash);
            }
        }
        let waiting = (0..self.len()).filter(|nth| self.rest_waits(*nth)).count();
        standing == self.held.len() && named.len() == self.rests.len() && waiting == self.placing.len()
    }

    /// The cells whose spills stand in, for a key's rest or a value held beside it, in order: each with the rest, if
    /// its key's stands in, and the value, if its value's does.
    ///
    /// A cell stands in only for a value held beside the leaf or a rest with no place yet, so where it holds neither
    /// no cell is read (W18).
    pub(super) fn waiting(&self) -> impl Iterator<Item = (usize, Option<&[u8]>, Option<&Value>)> + '_ {
        let cells = if self.held.is_empty() && self.placing.is_empty() { 0 } else { self.len() };
        (0..cells).filter_map(|nth| {
            let rest =
                self.cell(nth).key.rest.filter(|_| self.rest_waits(nth)).map(|spill| &self.rests[&spill.hash][..]);
            let value = self.held(nth);
            (rest.is_some() || value.is_some()).then_some((nth, rest, value))
        })
    }

    /// Its page as the commit writes it with its keys' rests placed at `keys` and its values at `values`, by cell,
    /// each spill written over its stand-in, under the commit's stamp and summed by `sum`: the page and its checksum.
    /// No row is made of it (W17): the rows it then holds are [`Buffer::rows_placed`], which a check may ask for.
    ///
    /// It is laid out in `room`, which holds nothing and asks for a page's room only if it has none (W48).
    pub(super) fn with_placed(
        &self,
        keys: &[(usize, Spill)],
        values: &[(usize, Spill)],
        stamp: Seq,
        sum: impl Fn(u32, &[u8]) -> u32,
        room: Vec<u8>,
    ) -> (Vec<u8>, u32) {
        debug_assert!(room.is_empty(), "a room to lay a page out in holds nothing");
        let mut page = room;
        page.extend_from_slice(&self.page);
        let mut changing = Changing::held(&mut page).expect("it is laid");
        self.settle(&mut changing);
        for &(nth, spill) in keys {
            changing.place_key(nth, spill).expect("a stand-in is a key's rest elsewhere");
        }
        for &(nth, spill) in values {
            changing.place_value(nth, spill).expect("a stand-in is a cell's value elsewhere");
        }
        let checksum = changing.finish_by(stamp, sum);
        (page, checksum)
    }

    /// The rows the page of [`Buffer::with_placed`] holds: its own, with each value placed where `values` says.
    pub(super) fn rows_placed(&self, values: &[(usize, Spill)]) -> Vec<Row> {
        let mut rows: Vec<Row> = (0..self.len()).map(|nth| (self.key(nth), self.value(nth))).collect();
        for &(nth, spill) in values {
            rows[nth].1 = Value::There(spill);
        }
        rows
    }

    pub(super) fn leaf(&self) -> Leaf<'_> {
        Leaf::open(&self.page).expect("it is held laid")
    }

    pub(super) fn len(&self) -> usize {
        self.leaf().len()
    }

    fn cell(&self, nth: usize) -> Cell<'_> {
        self.reads.one();
        self.leaf().cell(nth).expect("its cells are cells")
    }

    /// How many of its cells have been read, in a build with checks; nothing in any other.
    pub(super) fn reads(&self) -> u64 {
        self.reads.so_far()
    }

    /// The key of the `nth` cell, whole.
    fn key(&self, nth: usize) -> Bytes {
        let cell = self.cell(nth);
        let rest = cell.key.rest.map_or(&[][..], |spill| &self.rests[&spill.hash][..]);
        [self.leaf().prefix(), cell.key.here, rest].concat()
    }

    /// What the `nth` cell's row adds to the content hash, its key being `key`: hashed where it lies, with no key
    /// built and no value copied (W27).
    fn lifted(&self, key: &[u8], nth: usize) -> u128 {
        let cell = self.cell(nth);
        debug_assert!(
            {
                let (prefix, rest) =
                    (self.leaf().prefix(), cell.key.rest.map_or(&[][..], |spill| &self.rests[&spill.hash][..]));
                key.len() == prefix.len() + cell.key.here.len() + rest.len()
                    && key.starts_with(prefix)
                    && key[prefix.len()..].starts_with(cell.key.here)
                    && key.ends_with(rest)
            },
            "the cell is the key's"
        );
        match cell.value.rest {
            None => lift(key, cell.value.here),
            // One held beside the leaf, its cell's spill a stand-in, is hashed as it is held.
            Some(spill) => self.held.get(key).map_or_else(|| lift_hashed(key, &spill.hash), |held| held.lift(key)),
        }
    }

    /// The value of the `nth` cell, as a row has it: one held beside it if its spill stands in for one.
    fn value(&self, nth: usize) -> Value {
        if let Some(value) = self.held(nth) {
            return value.clone();
        }
        let cell = self.cell(nth);
        match cell.value.rest {
            Some(spill) => Value::There(spill),
            None => Value::Here(cell.value.here.into()),
        }
    }

    /// Its values that are not in its cells, as a row holds each, in order: where one lies, or one held beside the
    /// stand-in its cell has. The rows it holds have these values and no others but in their cells.
    ///
    /// Each cell is read once, from the leaf opened once, and again only where its value does lie elsewhere (W18).
    pub(super) fn elsewhere(&self) -> impl Iterator<Item = Value> + '_ {
        self.lying().map(|(nth, _)| self.value(nth))
    }

    /// What of its values lies in pages of its own: no stand-in.
    pub(super) fn spills(&self) -> impl Iterator<Item = Spill> + '_ {
        self.lying().filter(|(nth, _)| self.held(*nth).is_none()).map(|(_, spill)| spill)
    }

    /// Its cells whose values are not in them, each with the spill it has: every cell read once, the leaf opened
    /// once for all of them.
    ///
    /// Of a leaf that says every value of it is here, no cell is read (W29).
    fn lying(&self) -> impl Iterator<Item = (usize, Spill)> + '_ {
        let leaf = self.leaf();
        let cells = if leaf.every_value_here() { 0 } else { leaf.len() };
        (0..cells).filter_map(move |nth| {
            self.reads.one();
            leaf.cell(nth).expect("its cells are cells").value.rest.map(|spill| (nth, spill))
        })
    }

    /// How many bytes of a page it takes, as [`weight`] has a leaf of rows take: all of it but the room between its
    /// slots and its cells, and nothing if it holds nothing.
    fn weight(&self) -> usize {
        match self.len() {
            0 => 0,
            _ => self.page.len() - self.leaf().room_held(),
        }
    }

    /// Its rows, each value as the write holds it.
    pub(super) fn rows(&self) -> Vec<Row> {
        (0..self.len()).map(|nth| (self.key(nth), self.value(nth))).collect()
    }

    /// Its cells whose keys are in `range`. Its keys are in order, so they lie together: each end is searched for,
    /// and no cell between is looked at.
    fn within(&self, range: &Range, ordered: &mut u64) -> core::ops::Range<usize> {
        let start = match &range.0 {
            Bound::Unbounded => 0,
            Bound::Included(start) => self.find(start, ordered).unwrap_or_else(|at| at),
            Bound::Excluded(start) => self.find(start, ordered).map_or_else(|at| at, |at| at + 1),
        };
        let end = match &range.1 {
            Bound::Unbounded => self.len(),
            Bound::Included(end) => self.find(end, ordered).map_or_else(|at| at, |at| at + 1),
            Bound::Excluded(end) => self.find(end, ordered).unwrap_or_else(|at| at),
        };
        // A start past its end is a range of no cell.
        start..end
    }

    /// Its rows whose keys are in `range`, in order or backward, each given to `each` where it lies until `each`
    /// says to stop (W45): whether it went on to the end. A key is put together in `key`, the leaf's prefix written
    /// once and each key's part after it over the one before; a value is given as [`Lies`] says, and none is
    /// copied. It is the rows [`Buffer::rows`] makes, those of the range, and no row is made.
    fn walk<E>(
        &self,
        range: &Range,
        backward: bool,
        ordered: &mut u64,
        key: &mut Bytes,
        each: &mut Given<'_, E>,
    ) -> Result<bool, E> {
        let within = self.within(range, ordered);
        let leaf = self.leaf();
        let prefix = leaf.prefix().len();
        key.clear();
        key.extend_from_slice(leaf.prefix());
        for nth in 0..within.len() {
            let at = if backward { within.end - 1 - nth } else { within.start + nth };
            let cell = leaf.cell(at).expect("its cells are cells");
            key.truncate(prefix);
            key.extend_from_slice(cell.key.here);
            if let Some(spill) = &cell.key.rest {
                key.extend_from_slice(&self.rests[&spill.hash]);
            }
            let value = match cell.value.rest {
                None => Lies::Here(cell.value.here),
                // One held beside the leaf, its cell's spill a stand-in, is given as it is held.
                Some(spill) => match self.held.get(key.as_slice()) {
                    Some(Value::Here(bytes) | Value::Hashed(bytes, _)) => Lies::Here(bytes),
                    Some(held) => Lies::Held(held),
                    None => Lies::There(spill),
                },
            };
            if !each(key, value)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// How the `nth` cell's key compares with `key`.
    fn compare(&self, nth: usize, key: &[u8], ordered: &mut u64) -> Ordering {
        let rests = |spill: &Spill| Ok::<_, Malformed>(&self.rests[&spill.hash][..]);
        let past = cells::past(self.leaf().prefix(), key, ordered);
        cells::order_past(&past, &self.cell(nth).key, rests).expect("a rest is held")
    }

    /// Where `key` is, or where it would go: as `binary_search` gives it.
    fn find(&self, key: &[u8], ordered: &mut u64) -> Result<usize, usize> {
        // As a read searches a page of the store: its rests are held beside it, by the hash each spill says.
        let rests = |spill: &Spill| Ok::<_, Malformed>(&self.rests[&spill.hash][..]);
        cells::find(&self.leaf(), key, rests, ordered).expect("its cells are cells")
    }

    /// The change made where the buffer lies, if the prefix stands and the cells fit: a copy of the page if a mark
    /// or the store still holds it. Otherwise it is as it was.
    fn try_change(&mut self, key: &[u8], at: Result<usize, usize>, value: Option<&Value>) -> Tried {
        let limits = Limits::of(self.page.len());
        let prefix = self.leaf().prefix().len();
        let value_part = value.map(|value| Self::value_part(value, limits));
        let begins = key.starts_with(self.leaf().prefix());
        let ends = prefix + limits.key;
        // A long key put over keeps where its rest lies, or the stand-in it has; one put anew has a stand-in.
        let rest = match at {
            _ if key.len() <= ends => None,
            Ok(nth) => self.cell(nth).key.rest,
            Err(_) => Some(rest_stands_in(&key[ends..])),
        };
        // A long key taken out takes its rest, unless another cell has the same.
        let out = match (at, value) {
            (Ok(nth), None) => self.cell(nth).key.rest,
            _ => None,
        };
        let tried = match (at, value_part) {
            (Err(_), None) => return Tried::Made(0),
            // A key that does not begin with the prefix changes it.
            (_, Some(_)) if !begins => return Tried::LayAgain,
            (_, Some(value)) => {
                let key_part = match rest {
                    Some(rest) => Part { here: &key[prefix..ends], rest: Some(rest) },
                    None => Part::whole(&key[prefix..]),
                };
                let cell = Cell { key: key_part, value };
                // Changed where it lies, copied only where a mark shares it: a change refused writes nothing first.
                let mut changing = Changing::held(Rc::make_mut(&mut self.page))
                    .expect("a leaf held laid is laid as the writer lays it");
                let tried = match at {
                    Ok(nth) => changing.put_over(nth, &cell),
                    Err(nth) => changing.put(nth, &cell),
                };
                let moved = changing.moved();
                tried.map(|()| (moved, changing.took_elsewhere()))
            }
            (Ok(nth), None) => {
                let mut changing = Changing::held(Rc::make_mut(&mut self.page)).expect("it is laid");
                let tried = changing.delete(nth);
                let moved = changing.moved();
                tried.map(|()| (moved, changing.took_elsewhere()))
            }
        };
        match tried {
            Ok((moved, took)) => {
                self.took |= took;
                self.settled.set(None);
                if let Some(rest) = rest.filter(|rest| !self.rests.contains_key(&rest.hash)) {
                    Rc::make_mut(&mut self.rests).insert(rest.hash, key[ends..].to_vec());
                }
                // A long key put anew waits for a place for its rest; one taken out does not.
                match (at, value) {
                    (Err(_), Some(_)) if rest.is_some() => drop(Rc::make_mut(&mut self.placing).insert(key.to_vec())),
                    (Ok(_), None) if self.placing.contains(key) => drop(Rc::make_mut(&mut self.placing).remove(key)),
                    _ => {}
                }
                if let Some(out) = out {
                    let named =
                        (0..self.len()).any(|nth| self.cell(nth).key.rest.is_some_and(|spill| spill.hash == out.hash));
                    if !named {
                        Rc::make_mut(&mut self.rests).remove(&out.hash);
                    }
                }
                // What is held is held under the buffer's count of references, and copied where a mark shares it.
                match value {
                    Some(value) if waits(value, limits) => {
                        drop(Rc::make_mut(&mut self.held).insert(key.to_vec(), value.clone()))
                    }
                    _ if self.held.contains_key(key) => drop(Rc::make_mut(&mut self.held).remove(key)),
                    _ => {}
                }
                Tried::Made(moved)
            }
            Err(Refused::PrefixChanges | Refused::Full) => Tried::LayAgain,
            // A value a cell could hold that lies elsewhere, linked because no record held it beside its key, is a row
            // no leaf holds: the write is refused for its record, and until then it is held as rows.
            Err(Refused::NotACell) => Tried::ByRows,
            Err(Refused::PrefixTooLong) => unreachable!("a prefix stands or changes, and is never given"),
        }
    }

    /// Its page as the commit writes it: its bytes, under the commit's stamp, summed by `sum`. And the checksum.
    pub(super) fn written(&self, stamp: Seq, sum: impl Fn(u32, &[u8]) -> u32) -> (Vec<u8>, u32) {
        let mut page = self.page.to_vec();
        let mut changing = Changing::held(&mut page).expect("it is laid");
        self.settle(&mut changing);
        let checksum = changing.finish_by(stamp, sum);
        (page, checksum)
    }

    /// Settle what the page being written says of its values, if a change took a value elsewhere out of it (W29):
    /// the cells up to the first whose value lies elsewhere are read, and counted, once until it changes again. Of any
    /// other, none is.
    fn settle(&self, changing: &mut Changing<'_>) {
        if !self.took {
            return;
        }
        match self.settled.get() {
            Some(true) => changing.every_value_is_here(),
            Some(false) => {}
            None => {
                self.reads.many(changing.settle());
                self.settled.set(Some(changing.leaf().every_value_here()));
            }
        }
    }
}

impl Laid {
    /// A leaf of one buffer, whose rows hash to `hash`.
    pub(super) fn one(buffer: Buffer, hash: u128) -> Laid {
        Laid { run: vec![buffer], hash }
    }

    /// The leaf the writer lays for `rows`, as one buffer, if a buffer holds them.
    #[cfg(test)]
    fn lay(rows: &[Row], size: usize) -> Option<Laid> {
        let hash = rows.iter().fold(0u128, |hash, (key, value)| hash.wrapping_add(value.lift(key)));
        Buffer::lay(rows, size).map(|buffer| Laid::one(buffer, hash))
    }

    /// What its rows hash to, summed.
    pub(super) fn hash(&self) -> u128 {
        self.hash
    }

    /// Its buffer, if it is one.
    pub(super) fn single(&self) -> Option<&Buffer> {
        match &self.run[..] {
            [buffer] => Some(buffer),
            _ => None,
        }
    }

    fn size(&self) -> usize {
        self.run[0].page.len()
    }

    /// How many bytes it holds in memory: a page for each buffer, and its values with no place yet.
    pub(super) fn bytes(&self) -> usize {
        self.run.iter().map(Buffer::bytes).sum()
    }

    pub(super) fn len(&self) -> usize {
        self.run.iter().map(Buffer::len).sum()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Its long keys whose rests lie where they lie, by key: where the rest begins in the key, and its spill.
    pub(super) fn kept(&self) -> BTreeMap<Bytes, (usize, Spill)> {
        self.run.iter().flat_map(Buffer::kept).collect()
    }

    /// Its values that are not in its cells, as [`Buffer::elsewhere`] says them, buffer after buffer.
    pub(super) fn elsewhere(&self) -> impl Iterator<Item = Value> + '_ {
        self.run.iter().flat_map(Buffer::elsewhere)
    }

    /// How many cells of its buffers have been read, in a build with checks; nothing in any other.
    pub(super) fn reads(&self) -> u64 {
        self.run.iter().map(Buffer::reads).sum()
    }

    /// Its rows, as the path of rows holds them.
    /// Its keys, in order, whole: what is weighed of it where only its keys matter, with no value copied.
    pub(super) fn keys(&self) -> Vec<Bytes> {
        self.run.iter().flat_map(|buffer| (0..buffer.len()).map(move |nth| buffer.key(nth))).collect()
    }

    pub(super) fn rows(&self) -> Vec<Row> {
        self.run.iter().flat_map(Buffer::rows).collect()
    }

    /// Its rows whose keys are in `range`, in order or backward, each given to `each` where it lies until `each`
    /// says to stop (W45): whether it went on to the end. The buffers are in the order of their keys, so each is
    /// walked in its turn, the last first if backward.
    pub(super) fn walk<E>(
        &self,
        range: &Range,
        backward: bool,
        ordered: &mut u64,
        key: &mut Bytes,
        each: &mut Given<'_, E>,
    ) -> Result<bool, E> {
        for nth in 0..self.run.len() {
            let buffer = &self.run[if backward { self.run.len() - 1 - nth } else { nth }];
            if !buffer.walk(range, backward, ordered, key, each)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The row with `n` rows before it.
    pub(super) fn nth(&self, mut n: usize) -> Option<(Bytes, Value)> {
        for buffer in &self.run {
            let len = buffer.len();
            if n < len {
                return Some((buffer.key(n), buffer.value(n)));
            }
            n -= len;
        }
        None
    }

    /// How many bytes of a page it would take as one, as [`weight`] has a leaf of rows take.
    pub(super) fn weight(&self) -> usize {
        match self.single() {
            Some(buffer) => buffer.weight(),
            None => weight(&Node::Leaf(Rc::new(self.rows()), Read::default()), self.size(), 0),
        }
    }

    /// Where `key` is, or would go: in the last buffer whose first key is not past it, or the first. `ordered`
    /// counts each time the key is ordered against a buffer's prefix.
    pub(super) fn find(&self, key: &[u8], ordered: &mut u64) -> Place {
        let buffer = self.run[1..].partition_point(|buffer| buffer.compare(0, key, ordered) != Ordering::Greater);
        Place { buffer, at: self.run[buffer].find(key, ordered) }
    }

    /// The value at a place the key is.
    pub(super) fn get(&self, place: Place) -> Option<Value> {
        place.at.ok().map(|at| self.run[place.buffer].value(at))
    }

    /// Where a place is among all its rows, as `binary_search` gives it.
    pub(super) fn index(&self, place: Place) -> Result<usize, usize> {
        let before: usize = self.run[..place.buffer].iter().map(Buffer::len).sum();
        place.at.map(|at| before + at).map_err(|at| before + at)
    }

    /// Put `value` under `key`, which is at `place` (as [`Laid::find`] gave it), or take the key out for none: where
    /// its buffer lies if the prefix stands and the cells fit, and otherwise its buffer laid again by the writer, cut
    /// as the commit cuts a leaf if it no longer fits a page: filled first if it is the run's last, and evened if not.
    /// An emptied buffer goes from the run unless it is the only one. How many bytes it moved; or none if the change
    /// is not one a leaf holds, the leaf as it was and the change the rows' to make.
    pub(super) fn change(&mut self, key: &[u8], place: Place, value: Option<&Value>) -> Option<usize> {
        let size = self.size();
        // What the row there added to the hash, taken out if the change is made.
        let lost = place.at.ok().map_or(0, |at| self.run[place.buffer].lifted(key, at));
        let buffer = &mut self.run[place.buffer];
        let moved = match buffer.try_change(key, place.at, value) {
            Tried::Made(moved) => moved,
            Tried::ByRows => return None,
            Tried::LayAgain => {
                // Every cell of the buffer is laid again, a long key's rest kept where it begins where it began.
                let moved = buffer.weight();
                let kept = buffer.kept();
                let mut rows = buffer.rows();
                changed(&mut rows, key, place.at, value);
                // Cut as the commit cuts a leaf: the last of the run filled before the next is begun, so rows put in
                // order fill their buffers, and any other with its two evened, so rows put anywhere leave none nearly
                // empty beside a full one.
                let last = place.buffer + 1 == self.run.len();
                let mut laid = Vec::new();
                for (from, to, _) in leaf_cuts(rows.len(), |at| &rows[at], size, last) {
                    // A cut of rows a page holds is a buffer, unless a row is one no leaf holds.
                    laid.push(Buffer::lay_keeping(&rows[from..to], size, &kept)?);
                }
                drop(self.run.splice(place.buffer..=place.buffer, laid));
                moved
            }
        };
        if self.run.get(place.buffer).is_some_and(|buffer| buffer.len() == 0) && self.run.len() > 1 {
            drop(self.run.remove(place.buffer));
        }
        if self.run.is_empty() {
            self.run.push(Buffer::lay(&[], size).expect("nothing fits a page"));
        }
        self.hash = self.hash.wrapping_sub(lost).wrapping_add(value.map_or(0, |value| value.lift(key)));
        Some(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    /// A page as a commit writes it: one changed where it lies has the sum it was read with until then.
    fn written(buffer: &Buffer) -> Vec<u8> {
        buffer.written(Seq::new(1, 1), hardwood_format::hash::crc32c).0
    }

    /// A leaf laid in memory is not summed (W35). A commit seals its page under the commit's stamp, which is other
    /// bytes than it was laid with, and a change made where it lies leaves a sum stale: nothing reads one taken where
    /// it is laid. So its page says no sum, which is not its sum, until it is written.
    #[test]
    fn a_leaf_laid_in_memory_is_not_summed_until_it_is_written() {
        let rows: Vec<Row> = (0..10_u8).map(|n| (vec![b'k', n], Value::Here(vec![n; 8].into()))).collect();
        let buffer = Buffer::lay(&rows, 4096).expect("ten rows fit a page");
        assert_eq!(&buffer.page[4..8], &[0; 4], "no sum is taken of a page laid in memory");
        assert!(hardwood_format::page::check(&buffer.page).is_err(), "and none is not its sum");
        assert!(hardwood_format::page::check(&written(&buffer)).is_ok(), "written, it is sealed");
    }

    /// The room a leaf's page was read into is given back when the last buffer that holds the page is dropped
    /// (W48), and not before: a copy made after a savepoint holds the same page. A page laid in memory was read
    /// into no room and gives none back.
    #[test]
    fn a_buffer_dropped_gives_its_page_s_room_back_once_nothing_holds_the_page() {
        let rows: Vec<Row> = (0..10_u8).map(|n| (vec![b'k', n], Value::Here(vec![n; 8].into()))).collect();
        let laid = Buffer::lay(&rows, 4096).expect("ten rows fit a page");
        let rooms = Rc::new(Rooms::default());
        let mut room = rooms.take(4096);
        Rc::get_mut(&mut room).expect("nothing else holds it").copy_from_slice(&laid.page);
        let at = Rc::as_ptr(&room);
        let buffer = Buffer::of(room, BTreeMap::new(), &rooms);
        let copy = buffer.clone();
        drop(buffer);
        assert_eq!(rooms.kept(), (0, 0), "a copy holds the page still");
        drop(copy);
        assert_eq!(rooms.kept(), (1, 0), "and the last to hold it gives its room back");
        assert!(core::ptr::eq(at, Rc::as_ptr(&rooms.take(4096))), "the room it was read into");
        drop(laid);
        assert_eq!(rooms.kept(), (0, 0), "a page laid in memory gives none");
    }

    /// A key just as long as a cell holds past the prefix lies whole in its cell, and one a byte longer goes on
    /// elsewhere and waits for a place.
    #[test]
    fn a_key_a_cell_just_holds_is_laid_whole() {
        let limits = Limits::of(4096);
        for (more, waits) in [(0, 0), (1, 1)] {
            let long = [&b"k"[..], &vec![b'x'; limits.key + more]].concat();
            let rows: Vec<Row> =
                vec![(b"ka".to_vec(), Value::Here(vec![1].into())), (long, Value::Here(vec![2].into()))];
            let buffer = Buffer::lay(&rows, 4096).expect("two rows fit a page");
            assert_eq!((buffer.rests.len(), buffer.placing.len()), (waits, waits), "{more} past what a cell holds");
        }
    }

    /// What a build with checks asks of each buffer it writes says no of one that holds a value or a rest no cell of it
    /// names, a rest that is not its key's, or a key with a place to come that is none of its cells'.
    #[test]
    fn a_buffer_that_holds_what_no_cell_names_is_told() {
        let long = |last: u8| [&[b'k'; 600][..], &[last]].concat();
        let grown = Value::Here(vec![1; 8].into());
        let rows: Vec<Row> = vec![(b"a".to_vec(), grown.clone()), (long(1), grown.clone()), (long(2), grown.clone())];
        let buffer = Buffer::lay(&rows, 4096).expect("three rows fit a page");
        assert!(buffer.names_what_it_holds(), "as it is laid");
        assert_eq!((buffer.rests.len(), buffer.placing.len()), (2, 2), "both long keys wait for a place");
        let but = |change: &dyn Fn(&mut Buffer)| {
            let mut buffer = buffer.clone();
            change(&mut buffer);
            buffer.names_what_it_holds()
        };
        let another = || Blake3::of(b"another");
        assert!(!but(&|buffer| _ = Rc::make_mut(&mut buffer.held).insert(b"a".to_vec(), grown.clone())), "a value");
        assert!(!but(&|buffer| _ = Rc::make_mut(&mut buffer.rests).insert(another(), [1].into())), "a rest");
        assert!(!but(&|buffer| _ = Rc::make_mut(&mut buffer.placing).insert(b"none".to_vec())), "a key to place");
        // A rest of another length than its cell says, of keys that have their places: no key is then one to place.
        let placed = |longer: usize| {
            but(&|buffer| {
                Rc::make_mut(&mut buffer.placing).clear();
                Rc::make_mut(&mut buffer.rests).values_mut().for_each(|rest| rest.extend(vec![0; longer]));
            })
        };
        assert!(placed(0) && !placed(1), "a rest of another length");
    }

    /// A small generator, so that a seed draws the same run everywhere.
    struct Drawn(u64);

    impl Drawn {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    /// Held to the rows changed the same way: its rows are theirs; each buffer is the bytes the writer lays for its
    /// own rows, under the prefix they give it; and none is empty but the only one.
    fn holds(laid: &Laid, rows: &[Row], size: usize, what: &str) {
        let keys = |rows: &[Row]| rows.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&laid.rows()), keys(rows), "{what}");
        assert_eq!(format!("{:?}", laid.rows()), format!("{rows:?}"), "{what}");
        for buffer in &laid.run {
            let again = Buffer::lay(&buffer.rows(), size).expect("a buffer's rows are a buffer's");
            assert_eq!(written(buffer), written(&again), "{what}");
            assert!(buffer.len() > 0 || laid.run.len() == 1, "{what}: an empty buffer in a run");
            assert!(buffer.names_what_it_holds(), "{what}: a value held and not named by one cell");
        }
        assert_eq!(laid.len(), rows.len(), "{what}");
    }

    /// A walk of a leaf held as bytes gives the rows of a range that its rows have, in order or backward, each value
    /// as the leaf holds it, and stops where it is told to (W45). The ends of the range are drawn: a key the leaf
    /// has, one it has not, or none, each end of the range in or out of it, and a start past its end.
    fn walks(laid: &Laid, rows: &[Row], drawn: &mut Drawn, what: &str) -> usize {
        let end = |drawn: &mut Drawn| {
            let key = match drawn.below(3) {
                0 if !rows.is_empty() => rows[drawn.below(rows.len())].0.clone(),
                1 => [&b"user:"[..drawn.below(6)], &vec![b'a' + drawn.below(4) as u8; drawn.below(3)]].concat(),
                _ => vec![b'a' + drawn.below(4) as u8; drawn.below(3)],
            };
            match drawn.below(3) {
                0 => Bound::Unbounded,
                1 => Bound::Included(key),
                _ => Bound::Excluded(key),
            }
        };
        let range: Range = (end(drawn), end(drawn));
        let (backward, at_most) = (drawn.below(2) == 0, 1 + drawn.below(2 * rows.len() + 2));
        let mut within: Vec<&Row> =
            rows.iter().filter(|(key, _)| after_start(&range, key) && before_end(&range, key)).collect();
        if backward {
            within.reverse();
        }
        let mut given = Vec::new();
        let more = laid
            .walk::<()>(&range, backward, &mut 0, &mut Vec::new(), &mut |key, value| {
                let value = match value {
                    Lies::Here(bytes) => format!("here {bytes:?}"),
                    Lies::Held(value) => format!("held {value:?}"),
                    Lies::There(spill) => format!("there {spill:?}"),
                };
                given.push((key.to_vec(), value));
                Ok(given.len() < at_most)
            })
            .expect("nothing refuses");
        let as_held = |value: &Value| match value {
            Value::Here(bytes) | Value::Hashed(bytes, _) => format!("here {:?}", &bytes[..]),
            Value::There(spill) => format!("there {spill:?}"),
            held @ Value::Grown(_) => format!("held {held:?}"),
        };
        let rows: Vec<_> = within.iter().take(at_most).map(|(key, value)| (key.clone(), as_held(value))).collect();
        assert_eq!(given, rows, "{what}: {range:?}, backward {backward}, at most {at_most}");
        assert_eq!(more, within.len() < at_most, "{what}: {range:?}, whether it went on to the end");
        // A walk that refuses gives its refusal, and no row after it.
        let mut asked = 0;
        let refused = laid.walk(&range, backward, &mut 0, &mut Vec::new(), &mut |_, _| {
            asked += 1;
            if asked == at_most { Err(asked) } else { Ok(true) }
        });
        assert_eq!(refused, if within.len() < at_most { Ok(true) } else { Err(at_most) }, "{what}: {range:?}");
        within.len()
    }

    /// Drawn puts, puts over and deletes made of a leaf held as bytes, from nothing and past a page, each held to the
    /// same made of rows: a change in place, a buffer laid again where its prefix changes, one cut in two where it no
    /// longer fits, one emptied and gone; long keys, and values with no place yet; and what no leaf holds, a value a
    /// cell could hold that lies elsewhere, left to the rows with the leaf as it was. A mark taken before a change
    /// keeps what it had.
    #[test]
    fn a_change_is_the_rows_changed_and_each_buffer_the_writer_s_bytes() {
        let (mut seen, mut walked) = ([0_usize; 6], [0_usize; 4]);
        // Under Miri, which looks for undefined behaviour and not for an outcome missed, a few: all ran past four
        // hours (run 49455538826).
        let seeds: u64 = if cfg!(miri) { 3 } else { 200 };
        for seed in 1..=seeds {
            let mut drawn = Drawn(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let size = [512, 1024][drawn.below(2)];
            let limits = Limits::of(size);
            let mut laid = Laid::lay(&[], size).expect("nothing fits");
            let mut rows: Vec<Row> = Vec::new();
            for step in 0..300 {
                let stems: [&[u8]; 3] = [b"", b"user:", b"user:ab"];
                let mut key = stems[drawn.below(3)].to_vec();
                let len = if drawn.below(40) == 0 { limits.key + 8 } else { drawn.below(6) };
                key.extend((0..len).map(|_| b'a' + drawn.below(4) as u8));
                let value = match drawn.below(30) {
                    0 => Value::brought(vec![7; limits.value + 1].into()),
                    3 => Value::There(Spill {
                        len: 1 + drawn.below(limits.value) as u64,
                        page: PageNumber::new(5).expect("a page"),
                        hash: [1; 16],
                        head: false,
                    }),
                    2 => Value::Grown(Rc::new(Grown::of(&vec![9; limits.value + 1 + drawn.below(3000)]))),
                    1 => Value::There(Spill {
                        len: 9000,
                        page: PageNumber::new(5).expect("a page"),
                        hash: [1; 16],
                        head: false,
                    }),
                    _ => Value::Here(vec![drawn.below(256) as u8; drawn.below(40)].into()),
                };
                // Puts first, so the leaf grows past a page; then deletes, so its buffers empty and go.
                let keep = if step < 150 { drawn.below(4) != 0 } else { drawn.below(4) == 0 };
                let value = keep.then_some(value);
                // A delete is mostly of a key the leaf has.
                if !keep && !rows.is_empty() && drawn.below(8) != 0 {
                    key = rows[drawn.below(rows.len())].0.clone();
                }
                let place = laid.find(&key, &mut 0);
                let at = rows.binary_search_by(|(have, _)| have.as_slice().cmp(&key));
                assert_eq!(laid.index(place), at, "seed {seed}, step {step}");
                let (mark, before) = (laid.clone(), laid.rows());
                let what = format!("seed {seed}, step {step}, {key:?}, {}", value.is_some());
                let buffers = laid.run.len();
                let Some(moved) = laid.change(&key, place, value.as_ref()) else {
                    assert_eq!(format!("{:?}", laid.rows()), format!("{before:?}"), "{what}: as it was");
                    seen[5] += 1;
                    // Its rows are the rows': so a leaf of them begins again, as the write's path of rows would hold
                    // it, here a buffer laid from what fits.
                    continue;
                };
                assert!(moved <= size, "{what}: {moved} bytes moved in a buffer of {size}");
                changed(&mut rows, &key, at, value.as_ref());
                seen[usize::from(laid.run.len() > buffers) + 2 * usize::from(laid.run.len() < buffers)] += 1;
                seen[3] += usize::from(laid.run.len() > 1);
                assert_eq!(format!("{:?}", mark.rows()), format!("{before:?}"), "{what}: the mark");
                seen[4] +=
                    usize::from(mark.run.iter().zip(&laid.run).any(|(one, other)| !Rc::ptr_eq(&one.page, &other.page)));
                holds(&laid, &rows, size, &what);
                assert!(laid.keys().iter().eq(rows.iter().map(|(key, _)| key)), "{what}: its keys");
                let within = walks(&laid, &rows, &mut drawn, &what);
                walked[usize::from(within > 0) + usize::from(within > 1) + usize::from(within == rows.len())] += 1;
                // What its rows hash to moves with each change, whatever the row replaced was: in its cell, lying
                // elsewhere, or held beside the leaf with a stand-in in its cell (W27).
                let summed = rows.iter().fold(0u128, |hash, (key, value)| hash.wrapping_add(value.lift(key)));
                assert_eq!(laid.hash(), summed, "{what}: the hash");
            }
        }
        if cfg!(miri) {
            return;
        }
        // Changes in place, buffers cut in two and gone, runs past a page, marks kept, changes left to rows.
        assert!(seen.iter().all(|count| *count > 0), "{seen:?}");
        // Walks of no row, of one, of some and of every row.
        assert!(walked.iter().all(|count| *count > 500), "{walked:?}");
    }

    /// A buffer held by nothing else is changed where it lies: a put over, a put and a delete copy none of its page.
    /// Only a mark that shares it makes the first change copy it (the reviewer's probe on #354, which found every
    /// change copying the page).
    #[test]
    fn an_unshared_buffer_is_changed_where_it_lies() {
        let rows: Vec<Row> = (0..10_u8).map(|n| (vec![b'k', n * 2], Value::Here(vec![n; 8].into()))).collect();
        let mut laid = Laid::lay(&rows, 1024).expect("it fits");
        let mut copied = 0;
        for (n, value) in
            [(1_u8, Some(Value::Here(vec![1; 8].into()))), (4, Some(Value::Here(vec![2; 8].into()))), (2, None)]
        {
            assert_eq!(Rc::strong_count(&laid.run[0].page), 1, "held by nothing else");
            let before = Rc::as_ptr(&laid.run[0].page);
            let key = vec![b'k', n];
            let place = laid.find(&key, &mut 0);
            laid.change(&key, place, value.as_ref()).expect("made");
            copied += usize::from(!core::ptr::eq(before, Rc::as_ptr(&laid.run[0].page)));
        }
        assert_eq!(copied, 0, "an unshared page was copied by {copied} of 3 changes");
    }
}
