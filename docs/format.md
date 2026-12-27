# The format

What a hardwood database is on disk, at **version 1**. With this document alone a program can read every row of a
database that nothing has open, and tell one that is damaged.

[design.md](design.md) says why each thing is as it is. The layouts are in `crates/format`, and each is written out by
hand, byte by byte, in `crates/checks/tests/golden.rs`. The [examples](#examples) here are held to the code by
`crates/checks/tests/specification.rs`.

1. [Words used](#words-used)
2. [The files](#the-files)
3. [The data file](#the-data-file)
4. [A page](#a-page): [leaf](#a-leaf), [branch](#a-branch), [head](#a-head), [space](#a-space-page)
5. [Trees](#trees)
6. [The journal](#the-journal)
7. [Opening a database](#opening-a-database)
8. [Versions](#versions)
9. [Examples](#examples)

## Words used

- **Bytes** are numbered from 0. `a..b` is byte `a` to the byte before `b`. A size in a table is in bytes.
- **A number** is unsigned and stored least significant byte first. The exceptions are said where they are: a field a
  tree summarises, and the kernel's own [epochs tree](#the-kernels-own-trees).
- **Zero** in a table means the bytes are written as zero, and a reader refuses the file where they are not. The same
  holds for every bit of a flags byte that is given no meaning here. Nothing unknown is passed over.
- **Order** of keys is the order of their bytes as unsigned numbers, the first that differs deciding. A key that another
  begins with comes before it.
- **A checksum** is CRC32C: polynomial `0x1EDC6F41`, or `0x82F63B78` reflected, all ones going in, the result inverted.
  The CRC32C of `123456789` is `0xE3069283`. A checksum that lies within what it covers is taken as four zero bytes.
- **A hash** is the first 16 bytes of BLAKE3's output, in its plain mode with no key.
- **A page number** is 6 bytes: how many pages come before it in the data file. Page 0 holds the file's header and is
  never anything else, so a page number of zero means there is no page.
- **A sequence number** is 8 bytes. Its upper 32 bits are an **epoch** and its lower 32 a **place** in it, so that
  comparing two as numbers puts commits in order. Zero is none: the database before its first commit. Each session that
  writes has an epoch later than any before it and below 2^31, and its commits have the places 1, 2, 3 and on in it. No
  epoch is held to be the first: the kernel's first session has epoch 1, and a reader takes whatever the first is.
- **A stamp** is the sequence number of the commit that wrote a page. The pages of a tree built outside any commit and
  then made one ([operation 11](#an-operation)) have that of the commit that was newest as the building began.

## The files

A database is a directory.

| file | what it is |
| --- | --- |
| `data` | the data file: pages |
| `journal-<n>` | segment `n` of the journal, `n` in sixteen lower-case hexadecimal digits |
| `lock`, `writer`, `recovery`, `own-<n>`, `own-<n>.new`, `own-<n>.gone` | what processes that have it open share |

Only `data` and the journal are the database. The other files mean something while a process has the database open, and
nothing after: they are no part of this format, and a copy of a database that nothing has open does without them. A file
of any other name is not the kernel's.

**The journal is the only root.** The data file says nothing of where the trees begin, so it can't be read without its
journal.

## The data file

Its first bytes are the header, written once when the file is made. The rest of page 0 is zero.

| bytes | holds |
| --- | --- |
| 0..8 | `hardwood`; or `hardtest`, of a database made to be tested with, whose commits were never synced |
| 8..12 | the format version the database was made at |
| 12..16 | the page size: 4096, 8192, 16384, 32768 or 65536 |
| 16..32 | which database this is: sixteen bytes drawn at random when it was made |
| 32..36 | checksum of bytes 0..32 |

Read them in this order: the first eight bytes, the checksum, the version, the page size.

Pages follow one after another, and the file is a whole number of them long: a file of another length was cut short. It may
be longer than its pages in use, and what lies in a page that nothing names is nothing. It may be shorter than the end
[the space says](#a-space-page) too, where pages free at its end were given back to the system: every page from the end
of the file to that end is free.

## A page

Every page but page 0 and those that hold [bytes that lie elsewhere](#bytes-that-lie-elsewhere) begins with 16 bytes:

| bytes | holds |
| --- | --- |
| 0 | its kind: 1 a leaf, 2 a branch, 3 a head, 4 a space page |
| 1 | of a leaf, bit 0: every value of the leaf lies in its cell. Every other bit, and the byte of every other kind, zero |
| 2..4 | how many entries it has |
| 4..8 | checksum of the whole page |
| 8..16 | its stamp |

A branch, the catalog, a checkpoint and a space page each name a page with the checksum and the stamp it has. **A page named
so is to be believed only where all three agree:** its bytes come to the checksum it carries, and that checksum and its
stamp are what was said of it. The first alone does not tell a page left as it was before a later write. Two are named
otherwise: a [head](#a-head), by the length and the hash of its value, which it says too; and the last page of a
[space](#a-space-page) chain, by the hash of its bytes. Each comes to its own checksum as well.

**Room left between** a page's slots and its cells or entries is written as zeros, and no reader looks at it. Nor does
one look at what follows bytes that lie elsewhere in their last page, also written as zeros. Cells and entries lie against each other with nothing between them.

### Limits

What a page holds of one key or value depends on its size:

| | of the page | at 4096 |
| --- | --- | --- |
| a prefix, at most | an eighth | 512 |
| of a key or a separator after the prefix, at most | an eighth | 512 |
| of a value, at most | a quarter | 1024 |

### Bytes that lie elsewhere

A key or a value longer than that lies in pages of its own, and is named by 30 bytes, a **spill**:

| bytes | holds |
| --- | --- |
| 0..8 | how many bytes there are, at least one |
| 8..14 | the first page they lie in |
| 14..30 | their hash |

The bytes fill whole pages one after another from that page, with no page header, and the last is filled out with zeros,
which [no reader looks at](#a-page).
A value that has been appended to lies in more than one run of pages instead, and the page named is its
[head](#a-head). Whatever holds the spill says which.

### A leaf

Keys in order, each with its value.

| bytes | holds |
| --- | --- |
| 0..16 | the page's header; its entries are its cells |
| 16..18 | how long the prefix is, `p` |
| 18..18+p | the prefix: bytes every key of the leaf begins with |
| then | 2 for each cell, in the order of their keys: the byte of the page the cell begins at |
| then | nothing, up to the lowest cell |
| to the end | the cells, in any order |

A cell:

| size | holds |
| --- | --- |
| 1 | bit 0: the key goes on elsewhere. Bit 1: the value lies elsewhere. Bit 2: and has a head; only with bit 1. The rest zero |
| 2 | how many bytes of the key are here, `k` |
| 2 | how many bytes of the value are here, `v`: zero with bit 1 |
| k | those bytes of the key |
| 30 | with bit 0: a spill of the rest of the key |
| v | the value; or with bit 1, 30 bytes: a spill of all of it |

The key is the prefix, then the bytes here, then the bytes elsewhere. A key goes on elsewhere only where the cell has as
much of it as the [limit](#limits) lets it, and the spill of its rest names its first page, never a head: bit 2 is of
the value alone. A value lies elsewhere only where it is longer than
the limit.

Bit 0 of the page's byte 1 is set if no cell has bit 1, and not otherwise. No tree has a leaf with no cells, a tree with no
keys having no pages; one that is met has no rows, and the bit set.

### A branch

Separators in order, each with the page it leads to. There is at least one.

| bytes | holds |
| --- | --- |
| 0..16 | the page's header |
| 16..18 | how long the prefix is, `p` |
| 18 | how many bytes of summary each entry has, `s`: 0, 16, 32 or 48 |
| 19 | zero |
| 20..20+p | the prefix: bytes every separator of the branch begins with |
| then | 2 for each entry, in the order of their separators: the byte of the page the entry begins at |
| then | nothing, up to the lowest entry |
| to the end | the entries, in any order |

An entry:

| size | holds |
| --- | --- |
| 1 | bit 0: the separator goes on elsewhere. The rest zero |
| 2 | how many bytes of the separator are here, `k` |
| k | those bytes |
| 30 | with bit 0: a spill of the rest, as a leaf's key has one |
| 50 | the child |
| s | the summary of everything under the child, as the [tree's layout](#summaries) has it |

A child:

| bytes | holds |
| --- | --- |
| 0..6 | its page |
| 6..10 | the checksum that page carries |
| 10..18 | its stamp |
| 18..26 | the commit that last moved the [range](#which-commit-changed-what) this entry covers |
| 26..34 | how many keys are under it |
| 34..50 | the [content hash](#the-content-hash) of everything under it |

An entry covers the keys from its separator up to, and not with, the next entry's; the last covers the rest of what the
branch covers. A separator need not be a key of the tree, and is held to the same [limits](#limits) as a key. **The first separator is a fence:** it is what the branch's
parent has as the separator for this branch, and is empty on the way down to the tree's least key. No search compares it,
and no reader holds it to its parent's separator: a fence that is not that is no damage. A rest it has lies elsewhere as
any separator's does, held to its hash where it is read, and its pages are the tree's.

### A head

Where a value that was appended to lies.

| bytes | holds |
| --- | --- |
| 0..16 | the page's header; its entries are its runs |
| 16..24 | how many bytes the value is |
| 24..40 | their hash |
| then | 12 for each run, in the order of the bytes: its first page (6) and how many pages it is (6) |
| then | 32 for each bit set in `c`, where `c` is how many whole chunks of 1024 bytes come before the value's last chunk, of one byte to 1024 |
| to the end | zero |

The length and the hash are those the cell's spill says. The value is the pages of its runs one after another, cut to its
length: the runs have as many pages as that takes and no more.

The 32-byte values let an append go on with the hash without reading the value. Each is BLAKE3's chaining value, not its
root's, of one whole subtree of the chunks before the last, the largest first: of 11 chunks, the first eight, the next
two and the one after. A reader does not need them.

### A space page

What a commit says of which pages are in use. A program that only reads rows does not need it, and can read them where it is
damaged. One that is to write, or to account for every page, does, and has no use for a checkpoint whose chain it can't read.

What is said of the space is a chain of these pages, each a change to what the one before it comes to. What one page says is
whole: no list goes on in the next.

| bytes | holds |
| --- | --- |
| 0..16 | the page's header, its entries zero |
| 16..22 | the page before it in the chain, or zero for the first |
| 22..26 | the checksum that page carries, or zero |
| 26..34 | its stamp, or zero |
| 34..42 | the end: how many pages of the file have been given out, page 0 among them |
| 42..54 | how many entries each of six lists has, 2 bytes each |
| 54.. | the six lists, one after another |
| to the end | zero |

| list | an entry | size |
| --- | --- | --- |
| free extents, no longer free | the first page (8), how many pages (8) | 16 |
| free extents, now free | the same | 16 |
| waiting extents, no longer waiting | the commit that stopped using it (8), the first page (8), how many pages (8) | 24 |
| waiting extents, now waiting | the same | 24 |
| dropped subtrees, no longer dropped | the commit that dropped it (8), its root as a child (50), its level (1) | 59 |
| dropped subtrees, now dropped | the same | 59 |

Beginning from nothing, do what each page says from the chain's first to its last. What leaves a list was in it, and what
joins it was not. Each free and each waiting list is in order, with no entry twice: free extents by first page, waiting
ones by commit, as a number of 64 bits, and then first page. Every extent has at least one page, none is page 0, and none
goes past the end that the same page says. That end may be past the end of the data file, whose last free pages were
[given back](#the-data-file): those pages are free, as the lists say.

- **A free extent** holds nothing, and any commit may write there.
- **A waiting extent** is used by nothing since the commit it names, and is written over only once no reader and no
  checkpoint is older. The top bit of the commit says that no checkpoint ever had it, so that it waits for readers alone. It
  is no part of the commit's number, and puts these after all others in a list.
- **A dropped subtree** is out of use with everything under it, and its pages have not been listed yet: they are found by
  reading it. Its level is 1 for a leaf.

**Every page before the end is one of these, and only one:** page 0; a page that the catalog or a tree reaches, with what it has
elsewhere; a page of the chain; free; waiting; or under a dropped subtree.

## Trees

### How a tree is read

A tree is a root page and a height: the number of levels. At height 1 the root is a leaf. A page that many levels above
the leaves is a branch, and a page at level 1 is a leaf; any other kind there is damage. A tree with no keys has no root,
and its height is 0. Every key under an entry is in the range the entry covers, and keys and separators rise along a page;
a tree where they do not is damaged.

To find a key, at each branch take the last entry whose separator is not after the key, or the first entry if none is;
then look for the key in the leaf.

### The catalog

The catalog is a tree whose keys are the names of the other trees. Its branches have no summary. Its value for a tree:

| bytes | holds |
| --- | --- |
| 0..6 | the root's page, or zero for a tree with no keys |
| 6..10 | the checksum that page carries |
| 10..18 | its stamp |
| 18..26 | the commit that last gave the name a root [it did not write](#which-commit-changed-what), or zero if none has |
| 26..34 | how many keys the tree has |
| 34..50 | its [content hash](#the-content-hash) |
| 50..58 | the commit that made the tree |
| 58 | bit 0: the tree keeps a sum. Bit 1: it keeps a least and a greatest. The rest zero |
| 59..61, 61 | the field summed: the byte of a value it begins at, and how many bytes it is, 1 to 8. Zero without bit 0 |
| 62..64, 64 | the same of the field whose least and greatest are kept, 1 to 16 bytes. Zero without bit 1 |
| 65 | the tree's height |
| 66.. | the summary of the whole tree |

Of a tree with no keys, bytes 0..18, the count, the content hash, the height and the summary are zero.

### Which commit changed what

A program that has read a tree as of one commit finds what changed since without reading the rest: a page stamped no later
than that commit is as it was. The stamp alone is not enough where a page that was written before comes to stand for other
keys, so two fields say when that was. A program that reads the rows alone needs neither.

- **In a branch's entry** (bytes 18..26 of a child): the commit that last moved the range of keys the entry covers, from its
  separator to the next. It says nothing of which keys there are in it.
- **In the catalog** (bytes 18..26 of a value): the commit that last put a page it did not write itself in place as the root.
  A rename and a swap do, as does making a tree of pages already written, and so does a commit by which the tree lost its
  top levels and a page under them became the root. A tree first made has zero there.
- **Of the catalog's own root** (bytes 18..26 of the child a [checkpoint](#a-checkpoint) has): the commit that last put
  a root in place over the names it covers. That is the commit that first wrote the catalog, or one by which it lost
  its top levels; any other commit keeps what the root before it said. So unlike a tree's, a catalog first written has
  its own commit there.

### Summaries

A summary is 16 bytes of sum if the tree keeps one, then 16 of the least and 16 of the greatest if it keeps those: 0, 16,
32 or 48 bytes. Each is a number of 128 bits. A field in a value is an unsigned number with its **first byte the most
significant**, and every value of the tree is long enough to have it: a record that puts one that is not is damaged. Sums
wrap at 2^128. A child's summary is of every value under it, which is at least one.

### The content hash

A number of 128 bits, stored as 16 bytes. It is the sum, wrapping at 2^128, of a hash of each row, the 16 bytes of each
read as a number least significant byte first:

| a value of | the hash is of |
| --- | --- |
| at most 1024 bytes | the key's length as 8 bytes, the key, the value |
| more | the key's length with bit 63 set, as 8 bytes, the key, the hash of the value |

1024 is the bound at every page size. A tree with no keys has 0. The hash does not depend on how the tree is laid out, so
two databases with the same rows in a tree have the same hash for it.

**The content hash of a commit** is the sum of those of every tree, the kernel's own among them, and not of the catalog.

The counts, the hashes and the summaries are all of what is under them, so a program that has read a tree whole can hold it
to each of them. An opening need not.

### The kernel's own trees

A name that begins with a zero byte is the kernel's. No caller can make one. One that is not here is of a kernel after this,
and is read as any tree is.

| name | key | value |
| --- | --- | --- |
| `\0epochs` | an epoch that has ended, as 4 bytes, the most significant first | the place of its last commit, and the epoch of the commit that says so, 4 bytes each, the most significant first |
| `\0cursors` | a feed consumer's name | the last commit it has processed, a sequence number as it is stored |

## The journal

The journal is segments, each a file that begins with a header of 44 bytes:

| bytes | holds |
| --- | --- |
| 0..8 | `hwjournl` |
| 8..12 | the format version the database is at |
| 12..16 | zero |
| 16..32 | which database this is, as the data file says it |
| 32..40 | the segment's number, as its name says it |
| 40..44 | checksum of bytes 0..40 |

Records follow from byte 44, each where the one before ends. A segment is made at its full length and filled in, so what
is past its last record is zeros, or what is left of a record that was cut short. That length is 1048668 bytes or more,
room for the header, the longest record and a seal after it: the kernel makes them of 16 MiB, and the example's is of the
least.

### A record

| bytes | holds |
| --- | --- |
| 0..4 | how many bytes the record is, from its first: 40 to 1048576 |
| 4..8 | checksum of the whole record |
| 8 | its kind |
| 9..12 | zero |
| 12..16 | the epoch of the session that appended it |
| 16..24 | the newest commit known durable when it was appended |
| 24..40 | the hash of all the bytes of the record before it as they lie, its checksum among them, or zero for the first record of a database |
| 40.. | what its kind has |

| kind | is | has |
| --- | --- | --- |
| 1 | part: some of a transaction, with more to come | operations |
| 2 | commit: the last of a transaction | its sequence number (8), the content hash as of it (16), then operations |
| 3 | checkpoint: the data file holds the trees as of a commit | [114 bytes](#a-checkpoint) |
| 4 | epoch: a session begins to write | the commit of the checkpoint it stands on (8), and the commit [held before it](#held-before) (8), each zero for none |
| 5 | seal: the journal goes on in another segment | the number of that segment (8), which is this one's and one more |
| 6 | vouch: says only what its header does | nothing |

A record of kind 3 to 6 ends with what it has. A commit's epoch is the one in the record's header, and an epoch record stands
on a commit of an older epoch, or on zero, as a first session's does. A record that breaks any of this is not one there is, though it comes to its checksum.

### Held before

A database can be opened from its newest checkpoint, or from the one before, if the newest is damaged; and the pages of no
checkpoint older than that are kept, so nothing older may be begun from. Which commit that is, is said in two places:

- **A checkpoint's record** says the commit of the checkpoint that was newest as it was taken: an older commit, or zero. Zero
  is the empty database, which is then what there is to fall back to.
- **An epoch's record** says it of the checkpoint the session stands on: the same, or that checkpoint itself. The last is so
  where the session before ended with its newest checkpoint damaged and this one fell back: what it fell back to stands alone.

### A checkpoint

Of a record of kind 3, from byte 40:

| bytes | holds |
| --- | --- |
| 0..8 | the sequence number of the commit it is of |
| 8..24 | that commit's content hash |
| 24 | 1 if there is a catalog, 0 if the commit had no tree |
| 25..75 | the catalog's root, [as a branch has a child](#a-branch) |
| 75 | the catalog's height |
| 76..106 | the [space](#a-space-page): how many pages its chain has, times the page size (8); the chain's last page (6); the hash of that page's bytes (16) |
| 106..114 | the commit [held before it](#held-before), or zero |

With no catalog, bytes 25..76 are zero. Where the commit says nothing of the space, bytes 76..106 are.

### An operation

One byte says which, and what it has follows. **A string** is its length (4) and its bytes. Operations follow each other
with nothing between, up to the end of the record, and none is cut between two records.

| | operation | has |
| --- | --- | --- |
| 1 | put a value under a key | tree, key, value: strings |
| 2 | delete a key | tree, key: strings |
| 3 | delete a range | tree: a string; where it begins; where it ends |
| 4 | make a tree | tree: a string; its layout: bytes 58..65 of its [catalog entry](#the-catalog) (7) |
| 5 | drop a tree | tree: a string |
| 6 | rename a tree | the name it has, the name it is to have: strings |
| 7 | swap two trees | their names: strings |
| 8 | say where an epoch ended | the epoch (4), the place of its last commit (4) |
| 9 | put a value that lies in pages already | tree, key: strings; a spill with no head (30) |
| 10 | append to a value | tree, key, the bytes: strings |
| 11 | make a tree of pages already written | tree, its catalog entry, its extents: strings |
| 12 | say that the transaction maintains | nothing |

Each end of a range is one byte, and then a string unless it is 0: 0 is no bound, 1 is that key and it is in the range,
2 is that key and it is not. A range that ends before it begins has nothing in it.

What each does, where the name alone does not say:

- **1, 9, 10** make the tree, with no summaries, if there is none of that name. 1 and 9 replace a value that is there.
  10 puts the bytes after it, or is a put if there is none.
- **2, 3, 5** do nothing where there is nothing to take away. 2 and 3 leave a tree that has no keys left.
- **4** and **11** make a tree of a name no tree has.
- **6** gives a tree that is there a name no tree has. **7** gives each of two trees that are there the other's name, with
  its layout. Its two names are two: a tree swapped with itself is left as it is, and no record says it.
- **8** puts a row in [`\0epochs`](#the-kernels-own-trees), and makes that tree if it is not there. The key is the epoch, and
  the value the place and then the epoch of this commit: the same numbers as here, the other way round in their bytes.
- **9** names a value longer than 1024 bytes. Its hash is taken as it is said, and is held to the bytes when the value is
  read: doing the operation does not read them.
- **11** has a catalog entry with a root, and with bytes 18..26 and 50..58 zero, the commit itself being both. Each
  extent is the first page (6) and how many pages (8). The extents are every page the tree has, the rests of its keys,
  values and separators that lie elsewhere among them, a fence's too, and every page of each is the tree's: the root among them, whose stamp is an older commit.
- **12** changes nothing. It says that what the transaction wrote changes how something is stored and not what it means.

A record whose operation asks for a tree that is not there, or makes one that is, is damaged.

**What 9 and 11 name stays as it was written** for as long as a database may be opened from before that commit, whatever the
same transaction or a later one did with it: the value appended to, or the tree changed. So doing the operations again finds
every page they read.

## Opening a database

What follows reads the newest state of a database that no process has open. It writes nothing.

**1. The data file.** Read its [header](#the-data-file).

**2. The segments.** List the `journal-<n>` files and take the longest run of numbers, each one more than the last, that
ends at the highest. There is at least one, or this is not a database. Older ones are left from a deletion that was cut short, and are not read. Hold each header to its
checksum, its version, its number and the data file's sixteen bytes. The highest is passed over if its header is not
whole and the four bytes after where it would be are zero or not there: its making was cut short. Any other that is not
whole is damage.

**3. The records.** Read from the head of the run's first segment. The journal ends at the first place where

- there is no record: the segment ends, or the length there is no record's;
- the bytes do not come to their checksum; or
- the record does not carry the hash of the one before it. The run's first record is taken whatever it carries.

A record that comes to its checksum and follows the one before was written whole. If it is not [one there is](#a-record), by
its kind, its operations or what it says, the database is damaged, or is of a version that nothing says: refuse it, and do not
take it for the end.

After a seal, go on at byte 44 of the segment it names, and read nothing more of the one it is in. If that segment is not
there the journal ends with the seal. Where a segment's records end without a seal, the journal ends there, and the
segments after it in the run are not read.

**The end is no damage:** it is where the last write before a loss of power got to. A record damaged in the middle of the
journal reads as the end too, since nothing after it follows anything, and this format does not tell the two apart.

**4. The checkpoints that count.** Go over the records in order, with a list of checkpoints that begins empty, and two
commits, `on` and `held`, that begin as not set:

- a **checkpoint** whose commit's record was read before it is added to the list, in place of any of the same commit. If
  it is of the commit `on`, both are not set again;
- an **epoch** record takes out of the list every checkpoint of a later commit than it stands on. Then `on` is the commit it
  stands on, and `held` is the one it says is [held before](#held-before) that. Either may be zero, which is set and is the
  empty database.

The newest in the list is the one of the highest commit. What is held before it is `held` if `on` is its commit, and
otherwise what its own record says. With no checkpoint in the list, it is zero.

**5. The one to begin from.** Try those in the list from the newest down, and none of a commit older than what is held
before the newest. Take the first whose pages are as they are said to be. Of the newest, that is every page of the catalog
and of each tree stamped after what is held before it, from the root, and the hash of everything that lies elsewhere and
is named by those: a page stamped no later than that is not read, nor anything under it. Of an older one, it is every page from the root, and everything elsewhere. A page that comes to
its checksum and its stamp and breaks any rule of this document is not as it is said to be, as one that does not come to
them: try the next. Two things are not held here, as no reader of rows needs them: a head's chaining values, and that a
page's stamp is no later than the commit. If none will do, or there is none:

- begin from a database with no trees, if what is held before the newest is zero and the run begins at segment 0;
- otherwise the database can't be opened.

**6. The commits after it.** Go over the records again. Keep the operations of each part record. At a commit record, the
transaction is those and then its own: if its sequence number is higher than the checkpoint's commit, do them in order.
Any other record but a seal drops the parts kept. The content hash of what there is then is the one the record has; if it
is not, the database is damaged.

Parts with no commit after them are a transaction that was never made. What there is after the last commit is the
newest state.

**What is read is what rows lie in.** Past what step 5 reads to choose where to begin, a page and bytes that lie
elsewhere are held to what names them when a row that lies in them is read, and not before. What no row of the newest
state lies in is not read, and is no damage: a value under the checkpoint that a later commit replaced, or one that
operation 9 named and a later commit replaced. A reader of every row that meets damage in what a row lies in refuses
that read, as the kernel refuses the read and not the open.

**Operations 9 and 11 name pages in the data file**, written and synced before the record was. Every other operation has
in it all it needs.

## Versions

This is version 1. Until a release has users a change is made to it in place, and a database made before the change is
made again. The first release that has users locks it: a later version adds to this one, and what a file of this one says
goes on meaning what it means here ([design.md](design.md), What a later version may add).

- **The journal says which version a database is at.** Every segment of the run is held to it. The data file's header
  keeps the version the database was made at.
- **A program that meets a version it does not know refuses the database**, and does not call it damaged. A header whose
  checksum is right and whose version is another is whole.
- **What is added is something refused here:** a kind of page or of record, an operation, or a bit that is zero now. So a
  program that follows this document and passes nothing over can't misread a newer database. In a database at version 1
  each of them is damage: a version that adds one says another version in the journal's headers, which is refused before
  anything it adds is met.

## Examples

Each is held to the code by `crates/checks/tests/specification.rs`. A line has the place of its first byte and then bytes
in hexadecimal; after the bar is what they are. A line with no bar goes on with the one above. **Every byte not shown is
zero.** A commit is written here as its epoch and its place. Bytes are shown as they lie, so a number, a checksum among
them, is shown least significant byte first: the checksum `0xE3069283` would be shown `839206e3`.

### The two sums

| of | is |
| --- | --- |
| the checksum of `123456789` | `0xE3069283` |
| the hash of `abc` | `6437b3ac38465133ffb63b75273a8db5` |

### A whole database

It was made, two keys were put in a tree `fruit` in one transaction, a checkpoint was taken, and then `apple` was taken away and
`plum` put in another. What there is to read:

| tree | key | value |
| --- | --- | --- |
| `fruit` | `pear` | `green` |
| `fruit` | `plum` | `purple` |

**`journal-0000000000000000`**, of 1048668 bytes:

```text segment
   0: 68776a6f75726e6c                 | `hwjournl`
   8: 01000000                         | version 1
  12: 00000000                         | zero
  16: 616e206578616d706c65206f66206974 | which database
  32: 0000000000000000                 | segment 0
  40: 9dacfce5                         | checksum of bytes 0..40
  44: 38000000                         | a record of 56 bytes
  48: 4ffbdfb7                         | its checksum
  52: 04                               | kind 4: an epoch begins
  53: 000000                           | zero
  56: 01000000                         | of epoch 1
  60: 0000000000000000                 | the newest durable commit: none
  68: 00000000000000000000000000000000 | no record before it
  84: 0000000000000000                 | stands on no checkpoint
  92: 0000000000000000                 | and nothing is held before that
 100: 40000000                         | a record of 64 bytes
 104: 4a634b86                         | its checksum
 108: 02                               | kind 2: a commit
 109: 000000                           | zero
 112: 01000000                         | of epoch 1
 116: 0000000000000000                 | the newest durable commit: none
 124: 6b7df2ecdc319a169b352c37b6f6aee8 | the hash of bytes 44..100
 140: 0100000001000000                 | commit 1, 1: the making of the database
 148: 00000000000000000000000000000000 | the content hash of no trees
 164: 86000000                         | a record of 134 bytes
 168: 7ec295e6                         | its checksum
 172: 02                               | kind 2: a commit
 173: 000000                           | zero
 176: 01000000                         | of epoch 1
 180: 0000000000000000                 | the newest durable commit: none
 188: a8de6c8b52428f30eb81a108bb0dff2e | the hash of bytes 100..164
 204: 0200000001000000                 | commit 1, 2
 212: d3b0f60906db41fd945ec0666729e7bf | the content hash as of it
 228: 04                               | operation 4
 229: 050000006672756974               | make the tree: 5 bytes, `fruit`
 238: 00000000000000                   | with no summaries
 245: 01                               | operation 1
 246: 050000006672756974               | put, in the tree: 5 bytes, `fruit`
 255: 050000006170706c65               | the key: 5 bytes, `apple`
 264: 03000000726564                   | the value: 3 bytes, `red`
 271: 01                               | operation 1
 272: 050000006672756974               | put, in the tree: 5 bytes, `fruit`
 281: 0400000070656172                 | the key: 4 bytes, `pear`
 289: 05000000677265656e               | the value: 5 bytes, `green`
 298: 28000000                         | a record of 40 bytes
 302: 7bf9f4fa                         | its checksum
 306: 06                               | kind 6: a vouch
 307: 000000                           | zero
 310: 01000000                         | of epoch 1
 314: 0200000001000000                 | the newest durable commit: 1, 2
 322: 4499d7716296670c37f429981c3fdfe1 | the hash of bytes 164..298
 338: 9a000000                         | a record of 154 bytes
 342: 3c292262                         | its checksum
 346: 03                               | kind 3: a checkpoint
 347: 000000                           | zero
 350: 01000000                         | of epoch 1
 354: 0200000001000000                 | the newest durable commit: 1, 2
 362: 4a82678e10d8895821333123b9c8b0c2 | the hash of bytes 298..338
 378: 0200000001000000                 | of commit 1, 2
 386: d3b0f60906db41fd945ec0666729e7bf | its content hash
 402: 01                               | there is a catalog
 403: 030000000000                     | its root is page 3
 409: a32a4fae                         | which carries this checksum
 413: 0200000001000000                 | and this stamp: commit 1, 2
 421: 0200000001000000                 | no later commit gave it a root it did not write
 429: 0100000000000000                 | one key under it: one tree
 437: 6e398a37adb21468c7677982888b51d2 | the content hash of the catalog, taken as a tree
 453: 01                               | one level: the root is a leaf
 454: 0020000000000000                 | the space: its chain has two pages
 462: 040000000000                     | the last is page 4
 468: 4d0c7b1c1a3424b9fd1b7a35249eccb1 | the hash of that page
 484: 0000000000000000                 | nothing is held before it but the empty database
 492: 6f000000                         | a record of 111 bytes
 496: 424a029c                         | its checksum
 500: 02                               | kind 2: a commit
 501: 000000                           | zero
 504: 01000000                         | of epoch 1
 508: 0200000001000000                 | the newest durable commit: 1, 2
 516: 66c64f86daba740e286f066dbf3f3738 | the hash of bytes 338..492
 532: 0300000001000000                 | commit 1, 3
 540: ee3c3ae1f902ec90edf79a9e09cf5ccc | the content hash as of it
 556: 02                               | operation 2
 557: 050000006672756974               | delete, in the tree: 5 bytes, `fruit`
 566: 050000006170706c65               | the key: 5 bytes, `apple`
 575: 01                               | operation 1
 576: 050000006672756974               | put, in the tree: 5 bytes, `fruit`
 585: 04000000706c756d                 | the key: 4 bytes, `plum`
 593: 06000000707572706c65             | the value: 6 bytes, `purple`
```

The list of checkpoints has one, of commit 1, 2. Nothing is held before it, and its pages are as they are said to be, so the
commits after it are done from there, which is 1, 3 alone.

**`data`**, of 262144 bytes, which are 64 pages. Its first page is the header:

```text header
   0: 68617264776f6f64                 | `hardwood`
   8: 01000000                         | version 1
  12: 00100000                         | pages of 4096 bytes
  16: 616e206578616d706c65206f66206974 | which database this is
  32: 4711658e                         | checksum of bytes 0..32
```

Page 3 is the catalog:

```text catalog
   0: 01                               | a leaf
   1: 01                               | every value lies in its cell
   2: 0100                             | one cell
   4: a32a4fae                         | checksum of the page
   8: 0200000001000000                 | its stamp: commit 1, 2
  16: 0500                             | a prefix of 5 bytes
  18: 6672756974                       | `fruit`
  23: b90f                             | the cell is at 4025
4025: 00                               | nothing lies elsewhere
4026: 0000                             | no more of the key than the prefix
4028: 4200                             | 66 bytes of value
4030: 020000000000                     | the root of `fruit` is page 2
4036: c3540e9e                         | which carries this checksum
4040: 0200000001000000                 | and this stamp: commit 1, 2
4048: 0000000000000000                 | no commit gave it a root it did not write
4056: 0200000000000000                 | two keys
4064: d3b0f60906db41fd945ec0666729e7bf | its content hash
4080: 0200000001000000                 | made by commit 1, 2
4088: 00                               | no summaries
4089: 000000000000                     | so no fields
4095: 01                               | one level
```

Page 2 is the tree `fruit`, as of the checkpoint:

```text leaf
   0: 01               | a leaf
   1: 01               | every value lies in its cell
   2: 0200             | two cells
   4: c3540e9e         | checksum of the page
   8: 0200000001000000 | its stamp: commit 1, 2
  16: 0000             | no prefix
  18: f30f             | the first cell is at 4083
  20: e50f             | the second at 4069
4069: 00               | nothing lies elsewhere
4070: 0400             | 4 bytes of key
4072: 0500             | 5 of value
4074: 70656172         | `pear`
4078: 677265656e       | `green`
4083: 00               | nothing lies elsewhere
4084: 0500             | 5 bytes of key
4086: 0300             | 3 of value
4088: 6170706c65       | `apple`
4093: 726564           | `red`
```

Page 4 is the last of the space, which a reader of the rows has no need of:

```text space
   0: 04                       | a space page
   1: 00                       | zero
   2: 0000                     | zero
   4: 3fe00b33                 | checksum of the page
   8: 0200000001000000         | its stamp: commit 1, 2
  16: 010000000000             | the one before it is page 1
  22: 64484ed0                 | which carries this checksum
  26: 0100000001000000         | and this stamp: commit 1, 1
  34: 0500000000000000         | five pages are given out: 0 to 4
  42: 000000000000000000000000 | nothing is free, waiting or dropped, and nothing was
```

Page 1 is the first of the space, which page 4 names as the one before it:

```text space-first
   0: 04                       | a space page
   1: 00                       | zero
   2: 0000                     | zero
   4: 64484ed0                 | checksum of the page
   8: 0100000001000000         | its stamp: commit 1, 1, the making of the database
  16: 000000000000             | no page before it
  22: 00000000                 | so no checksum
  26: 0000000000000000         | and no stamp
  34: 0200000000000000         | two pages are given out: 0 and 1
  42: 000000000000000000000000 | nothing is free, waiting or dropped, and nothing was
```

Commit 1, 3 wrote pages as well. They are in the file, and no checkpoint names them yet: what it did is in the journal, and
from there a reader has it. Opened with those pages zero, the database is the same.

### A branch

Of a tree that keeps a sum of the four bytes at 0 of its values, and the least and the greatest of the two at 4. It has the
keys `row/1` to `row/5`. Their values are of 1000 bytes, and begin `00000001 0101`, `00000002 0102` and on to
`00000005 0105`; the other 994 bytes of `row/n` are each the byte `n`.

```text branch
   0: 02                               | a branch
   1: 00                               | zero
   2: 0200                             | two entries
   4: fa3478fd                         | checksum of the page
   8: 0200000001000000                 | its stamp: commit 1, 2
  16: 0000                             | no prefix
  18: 30                               | 48 bytes of summary an entry
  19: 00                               | zero
  20: 9b0f                             | the first entry is at 3995
  22: 310f                             | the second at 3889
3889: 00                               | nothing lies elsewhere
3890: 0500                             | 5 bytes of separator
3892: 726f772f35                       | `row/5`
3897: 050000000000                     | the child is page 5
3903: 00ce7e6d                         | which carries this checksum
3907: 0200000001000000                 | and this stamp: commit 1, 2
3915: 0200000001000000                 | the commit that last moved its range: 1, 2
3923: 0100000000000000                 | one key under it
3931: 8f021da2fa2ea3e2dcdfba429ef46dc7 | their content hash
3947: 05000000000000000000000000000000 | the sum of their first field: 5
3963: 05010000000000000000000000000000 | the least of their second: 0x0105
3979: 05010000000000000000000000000000 | and the greatest
3995: 00                               | nothing lies elsewhere
3996: 0000                             | no separator: the fence
3998: 040000000000                     | the child is page 4
4004: 683c6fce                         | which carries this checksum
4008: 0200000001000000                 | and this stamp: commit 1, 2
4016: 0200000001000000                 | the commit that last moved its range: 1, 2
4024: 0400000000000000                 | four keys under it
4032: e0487656bddd3c3a431c74162c4278b2 | their content hash
4048: 0a000000000000000000000000000000 | the sum of their first field: 10
4064: 01010000000000000000000000000000 | the least of their second: 0x0101
4080: 04010000000000000000000000000000 | and the greatest: 0x0104
```

### A head

Of a value of 5000 bytes, all `a`, that 7000 more were appended to, all `b`, in a later transaction. Its last chunk is its
twelfth, of 736 bytes, so there are eleven before it: eight, two and one. The append copied the value's last page, which was
not full, so the value is the first page as it was, and two more.

```text head
   0: 03                               | a head
   1: 00                               | zero
   2: 0200                             | two runs
   4: 934f3f21                         | checksum of the page
   8: 0300000001000000                 | its stamp: commit 1, 3
  16: e02e000000000000                 | the value is 12000 bytes
  24: 726f9620379c158d9ee38a10dc130f8f | their hash
  40: 020000000000                     | the first run begins at page 2
  46: 010000000000                     | and is 1 page
  52: 0b0000000000                     | the second begins at page 11
  58: 020000000000                     | and is 2 pages
  64: 4b22e1da7e2407c31eb1b56be349b870 | the chaining value of chunks 0..8
  80: 6ef12de26e4d9817c33fe477c5289f51
  96: 88f7c26d9a06810f8e3dfa4c0a73df88 | of chunks 8..10
 112: 33cf8ab05dd7c646c6ed8b4b7bf57192
 128: 3673f6cd0c96ee02c6f2b218ca4b5e97 | of chunk 10
 144: 2fd694959b5f94dc3eee22c9a7ba908f
```
