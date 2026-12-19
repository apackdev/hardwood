//! The examples of `docs/format.md`, held to what the kernel writes.
//!
//! Each example there is a block of lines, a place in a file or a page and the bytes from there on, with what they are
//! after them. Whatever a block leaves out is zero, as the document says. So a block is a whole file or a whole page, and
//! is compared whole with the one the kernel writes of the rows the document says it is of. A block that is not is
//! printed as it should be.
//!
//! The database shown whole is opened from what is shown of it alone, and has the rows the document says: nothing a
//! reader needs is left out.

use std::ops::Bound;

use hardwood_format::branch::Child;
use hardwood_format::catalog::{self, Field, Layout};
use hardwood_format::hash::{Blake3, crc32c};
use hardwood_format::head::Head;
use hardwood_format::journal::{Kind, Record};
use hardwood_format::leaf::Leaf;
use hardwood_format::{PageNumber, file};
use hardwood_kernel::commit::{Hold, Unlocked};
use hardwood_kernel::journal::LEAST;
use hardwood_kernel::tree::At;
use hardwood_sim::machine::{Machine, Name};

const DOCUMENT: &str = include_str!("../../../docs/format.md");
const PAGE: usize = 4096;
const WHICH: file::Database = *b"an example of it";

/// The lines of the block named `name`.
fn block(name: &str) -> impl Iterator<Item = &'static str> {
    let begins = format!("```text {name}\n");
    let after = DOCUMENT.split_once(&begins).unwrap_or_else(|| panic!("the document has no block {name}")).1;
    after.split_once("```").expect("it ends").0.lines()
}

/// What the block named `name` shows, in `len` bytes that are zero where it says nothing.
fn shown(name: &str, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    let mut upto = 0;
    for line in block(name) {
        let said = line.split_once('|').map_or(line, |(said, _)| said);
        let (at, has) = said.split_once(':').unwrap_or_else(|| panic!("{name}: no place: {line}"));
        let at: usize = at.trim().parse().unwrap_or_else(|_| panic!("{name}: a place is a number: {line}"));
        let has: Vec<u8> = has
            .split_whitespace()
            .flat_map(|run| (0..run.len()).step_by(2).map(move |nth| &run[nth..nth + 2]))
            .map(|byte| u8::from_str_radix(byte, 16).unwrap_or_else(|_| panic!("{name}: not bytes: {line}")))
            .collect();
        assert!(at >= upto, "{name}: each line is past the one before: {line}");
        bytes[at..at + has.len()].copy_from_slice(&has);
        upto = at + has.len();
    }
    bytes
}

/// Bytes as a block has them: every run of sixteen that is not all zero.
fn as_a_block(bytes: &[u8]) -> String {
    let lines = (0..).step_by(16).zip(bytes.chunks(16)).filter(|(_, run)| run.iter().any(|byte| *byte != 0));
    lines
        .map(|(at, run)| format!("{at}: {}\n", run.iter().map(|byte| format!("{byte:02x}")).collect::<String>()))
        .collect()
}

fn is_shown(name: &str, bytes: &[u8]) {
    let written = as_a_block(bytes);
    assert!(shown(name, bytes.len()) == bytes, "the block {name} is not what the kernel writes:\n{written}");
}

fn bytes_of(machine: &Machine, name: Name) -> Vec<u8> {
    machine.bytes(name).expect("it is there")
}

fn page(data: &[u8], number: PageNumber) -> &[u8] {
    let at = usize::try_from(number.get()).expect("it is in the file") * PAGE;
    &data[at..at + PAGE]
}

/// The records of a segment, in order, each with the byte it begins at.
fn records(segment: &[u8]) -> Vec<(usize, Record<'_>)> {
    let (mut at, mut records) = (44, Vec::new());
    while let Ok(record) = Record::read(&segment[at..]) {
        let begins = at;
        at += record.bytes();
        records.push((begins, record));
    }
    records
}

/// What the newest checkpoint of a segment names: the catalog's root, and the last page of the space.
fn checkpoint(segment: &[u8]) -> (Child, PageNumber) {
    let found = records(segment).into_iter().rev().find_map(|(_, record)| match record.kind {
        Kind::Checkpoint { root: Some((root, 1)), space: Some(space), .. } => Some((root, space.page)),
        _ => None,
    });
    found.expect("it has one, of a catalog of one leaf")
}

/// What the catalog, a leaf, says of `tree`.
fn entry(data: &[u8], catalog: Child, tree: &[u8]) -> catalog::Entry<'static> {
    let leaf = Leaf::whole(page(data, catalog.page)).expect("it is a leaf");
    let mut cells = leaf.cells().map(|cell| cell.expect("it is one"));
    let found = cells.find(|cell| [leaf.prefix(), cell.key.here].concat() == tree).expect("the tree is there");
    let value = found.value.here;
    catalog::Entry::read(value.to_vec().leak()).expect("it is one")
}

/// The database the document shows whole.
fn small() -> (Vec<u8>, Vec<u8>) {
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
    hold.transact(|db| {
        db.put(b"fruit", b"apple", b"red")?;
        db.put(b"fruit", b"pear", b"green")
    })
    .expect("it is committed");
    hold.sync().expect("it syncs");
    hold.checkpoint().expect("it is taken");
    hold.transact(|db| {
        db.delete(b"fruit", b"apple")?;
        db.put(b"fruit", b"plum", b"purple")
    })
    .expect("it is committed");
    (bytes_of(&machine, Name::Data), bytes_of(&machine, Name::Segment(0)))
}

/// The rows whose branch and head the document shows.
fn larger() -> (Vec<u8>, Vec<u8>) {
    let machine = Machine::new();
    let mut hold = Hold::make(machine.process(), PAGE as u32, WHICH, LEAST, 1).expect("it is made");
    let layout = Layout { sum: Some(Field { at: 0, width: 4 }), least_and_greatest: Some(Field { at: 4, width: 2 }) };
    hold.transact(|db| {
        db.create_tree(b"rows", layout)?;
        (1..=5u8).try_for_each(|n| {
            let value = [&[0, 0, 0, n, 1, n][..], &[n; 994]].concat();
            db.put(b"rows", &[b"row/", &[b'0' + n][..]].concat(), &value).map(drop)
        })?;
        db.append(b"text", b"reply", &[b'a'; 5000]).map(drop)
    })
    .expect("it is committed");
    hold.transact(|db| db.append(b"text", b"reply", &[b'b'; 7000])).expect("it is committed");
    hold.sync().expect("it syncs");
    hold.checkpoint().expect("it is taken");
    (bytes_of(&machine, Name::Data), bytes_of(&machine, Name::Segment(0)))
}

/// What the document says of the two sums, as `of` and the value after it in the table.
fn said_of(of: &str) -> &'static str {
    let row = DOCUMENT.lines().find(|line| line.starts_with("| the ") && line.contains(&format!("`{of}`")));
    row.expect("the document says it").split('`').nth(3).expect("its value")
}

// holds: format.the-examples-are-the-kernel-s
#[test]
fn each_example_is_what_the_kernel_writes() {
    assert_eq!(said_of("123456789"), format!("{:#010X}", crc32c(0, b"123456789")).replace("0X", "0x"));
    let hash: String = Blake3::of(b"abc").iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(said_of("abc"), hash);

    let (data, segment) = small();
    is_shown("segment", &segment);
    assert!(DOCUMENT.contains(&format!("`journal-0000000000000000`**, of {} bytes", segment.len())));
    let pages = data.len() / PAGE;
    assert!(DOCUMENT.contains(&format!("**`data`**, of {} bytes, which are {pages} pages", data.len())));
    let (catalog, space) = checkpoint(&segment);
    let (fruit, ..) = entry(&data, catalog, b"fruit").root.expect("it has one");
    let numbers = [catalog.page, fruit, space].map(PageNumber::get);
    assert_eq!(numbers, [3, 2, 4], "the document says which page each is");
    is_shown("header", &data[..PAGE]);
    is_shown("catalog", page(&data, catalog.page));
    is_shown("leaf", page(&data, fruit));
    is_shown("space", page(&data, space));
    // The one before it, whose checksum and stamp the last says: the chain shown is whole.
    let last = page(&data, space);
    let first = PageNumber::new(u64::from_le_bytes([&last[16..22], &[0, 0][..]].concat().try_into().expect("eight")));
    assert_eq!(first.map(PageNumber::get), Some(1), "the document says it is page 1");
    let first = page(&data, first.expect("it is one"));
    is_shown("space-first", first);
    let carried = crc32c(0, &[&first[..4], &[0; 4], &first[8..]].concat());
    assert_eq!((carried.to_le_bytes(), &first[8..16]), (last[22..26].try_into().expect("four"), &last[26..34]));

    let (data, segment) = larger();
    let (catalog, _) = checkpoint(&segment);
    is_shown("branch", page(&data, entry(&data, catalog, b"rows").root.expect("it has one").0));
    let text =
        Leaf::whole(page(&data, entry(&data, catalog, b"text").root.expect("it has one").0)).expect("it is a leaf");
    let reply = text.cells().next().expect("it has one").expect("it is a cell").value.rest.expect("it lies elsewhere");
    is_shown("head", page(&data, reply.page));
    let head = Head::read(page(&data, reply.page)).expect("it is a head");
    assert_eq!((head.len(), head.stack().count()), (12_000, 3), "as the document says of it");
}

/// The database shown whole, made of what is shown and zeros, opens to what the document says there is to read: with the
/// page a reader of the rows is said not to need, and without it.
// holds: format.the-examples-are-the-kernel-s
#[test]
fn the_database_shown_is_one_that_opens_to_the_rows_said() {
    for space in [true, false] {
        let mut data = vec![0; small().0.len()];
        for (name, number) in [("header", 0), ("space-first", 1), ("leaf", 2), ("catalog", 3), ("space", 4)] {
            if !name.starts_with("space") || space {
                data[number * PAGE..][..PAGE].copy_from_slice(&shown(name, PAGE));
            }
        }
        let files = [(Name::Data, data), (Name::Segment(0), shown("segment", small().1.len()))];
        let machine = Machine::left_with(files, None, 64 << 20);
        let mut opened = Unlocked::open(machine.process(), WHICH, LEAST).expect("it opens");
        let all = (Bound::Unbounded, Bound::Unbounded);
        let read = opened.read(|db| {
            let names = db.trees(At::Writing)?;
            names
                .into_iter()
                .map(|name| Ok((db.scan(At::Writing, &name, &all, false, 10)?, name)))
                .collect::<Result<Vec<_>, _>>()
        });
        let mut rows = Vec::new();
        for (has, tree) in read.expect("it is read") {
            for (key, value) in has {
                let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).expect("it is text");
                rows.push(format!("| `{}` | `{}` | `{}` |", text(&tree), text(&key), text(&value)));
            }
        }
        assert_eq!(rows, ["| `fruit` | `pear` | `green` |", "| `fruit` | `plum` | `purple` |"], "space {space}");
        assert!(DOCUMENT.contains(&rows.join("\n")), "the document says them");
        // To write, the space is read too, and one that cannot be is as good as no checkpoint: the journal has it all.
        assert!(Hold::open(machine.process(), WHICH, LEAST).is_ok(), "space {space}: it opens to write");
    }
}
