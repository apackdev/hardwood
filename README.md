# hardwood

A storage kernel in Rust, in LMDB's lineage: a copy-on-write B+tree read in place through a map, one writer at a
time, many processes on one set of files. It adds what LMDB's interface cannot give: a commit journal as the point
of durability, trees that carry counts, summaries and the commit that last changed each page, reads that record what
they touched, and values of any size read in place.

It is built alone, first for [elmdb](https://github.com/apackdev/elmdb), which runs on it, and is meant to serve
projects that are not elmdb.

**Hardwood has passed all six stages.** The [Stage 5 qualification](docs/plan.md#where-it-stands) covers Linux,
macOS and Windows. A new database has pages of 4 KiB, which elmdb takes as they are, and an existing one keeps the page
size in its header. The [format](docs/format.md) is version 1, and is changed in place until a release has users.

Any number of processes can open the same directory with `Db::open`. A commit goes through the journal and is
durable when the caller asks. After a crash the database recovers from its newest checkpoint and the journal
that follows it. A read can record what it touched and use stamps to check whether that changed since a commit.
Values of any size can be staged outside a commit and linked into one. [The claims](docs/claims.md) give the
evidence for each stage.

**What it steers clear of.** LMDB here is the 0.9 line, which elmdb ran on before.

| In LMDB | Here |
| --- | --- |
| Pages carry no checksum, so a damaged one is read as if it were whole | Every page has one, held by its parent as well, and a read that reaches a damaged page is refused |
| Some options trade safety for speed: `MDB_NOSYNC` can leave a corrupt file after a crash, `MDB_NOLOCK` leaves locking to the caller, and `MDB_WRITEMAP` lets a stray write in the process reach the file | There is one, for tests: `Options::test_no_sync` does not sync, and a crash of the machine can cost the file. The file is marked as made with it, and an open without it refuses the file |
| A read left open keeps the space freed after it from being used again, and the file grows | A read has a lease: once it runs out the space may be used, and the read is refused, never given other bytes. A running backup is the exception |
| A reader that died keeps its slot until something calls `mdb_reader_check` | Its process's lock goes with it, and nobody has to clean up |
| The map's size is chosen up front, and a write that needs more is refused | There is no size to choose |
| The number of readers is fixed at open, 126 unless set | There is no limit to set |
| A custom comparator is not recorded in the file, and opening it with another one can damage it | Keys are ordered as bytes, with codecs for numbers, strings and tuples, so there is none to remember |
| A durable commit syncs pages scattered over the data file | It syncs the journal, and a small one is [faster than LMDB's](records/speed.durable-commit-faster.md) |

**What to know coming from LMDB.**

- **A commit is durable when you ask.** LMDB syncs every commit unless told not to. Here `Db::write` returns before
  any sync, and `Db::wait_durable` syncs: without it a loss of power can take the newest commits, and leaves the
  database whole.
- **A long read can be refused.** A read that outlives its lease can fail with `Error::Expired`, to be begun again,
  where LMDB's goes on and the file grows.
- **Puts are slower where nothing is synced.** They take longer than LMDB's
  ([docs/track.md](docs/track.md) has the readings), and filling a tree with many of them takes several times as long
  ([#464](https://github.com/apackdev/hardwood/issues/464)). The checksums, the journal and the content hash are
  much of it. To fill a tree, load it instead, as below.
- **The first open after a crash recovers.** It checks the newest checkpoint and replays the journal after it, where
  LMDB has nothing to do.

**To fill a tree, load it and do not put it.** For an import, a restore or an index built again, sort the rows by key
and give them to `Db::load`. It builds the tree aside and one small commit puts it in place:

```rust
let mut rows = db.load();
for (key, value) in sorted {
    rows.put(key, value)?;
}
let rows = rows.seal()?;
let (_, commit) = db.write(|tx| tx.plant(b"notes", &rows))?;
db.wait_durable(commit.seq)?;
```

Each page is written once and none of the rows goes through the journal, so it is much the faster way, and other
processes can write meanwhile. The keys are in order, and the tree is a new one: to replace a tree, drop it in the
write that plants. Rows that join a tree already there are put.

There is one writer at a time, as in LMDB. A checkpoint gives long runs of free space back to the system, which LMDB
never does, but pages are not yet moved together to free more. And LMDB has years of use behind it, where this has
its checks and no release.

What is here:

- `crates/format`: every on-disk layout, and the two hash functions, BLAKE3 cut to 128 bits and CRC32C.
- `crates/kernel`: the tree over a page store, with named trees, counts and summaries, savepoints and free space,
  and the journal, checkpoints, recovery, locks and reader slots, as a machine over a narrow seam to the system. It
  sees no system: no file, clock, thread or randomness.
- `crates/sys`: the real system behind that seam, a directory of files with its locks, shared memory, wake and
  clock, on Linux, macOS and Windows.
- `crates/hardwood`: the door, a database in a directory written in commits of nested units, read by snapshots.
- `crates/reference`: the same contract as the simplest program that meets it, an ordered map for each tree.
- `crates/sim`: a file in memory that records what was asked of it and refuses calls from a seed.
- `crates/checks`: the kernel held to the reference and to LMDB on operations drawn from a seed, its file walked
  without it, every layout held to bytes written by hand, and the hashes held to their official vectors. Each was
  written by someone other than the code's author.
- `crates/exemplars`: each thing elmdb and apack-state need, done on the door the way they would do it.
- `fuzz/`: any bytes given to everything that reads a file, and any files opened as a database.
- `crates/models`: every protocol of the design as a model, checked in every state it can reach, for what must
  never happen and for what must come to pass.
- `crates/probes`: what the design assumes of Linux, macOS and Windows, as tests run on each.
- `crates/measure`: the readings, LMDB as elmdb uses it among them, that the kernel is to be measured against.

| Read | For |
| --- | --- |
| [docs/design.md](docs/design.md) | What the kernel is |
| [docs/format.md](docs/format.md) | What a database is on disk, enough to read one without this code |
| [docs/plan.md](docs/plan.md) | The stages, what closes each, what is open, what was decided against |
| [docs/claims.md](docs/claims.md) | Everything the design claims, and what holds each so far |
| [docs/elmdb.md](docs/elmdb.md) | What elmdb needs of it, and how elmdb moves onto it |
| [docs/repository.md](docs/repository.md) | Why the repository is shaped as it is |

```bash
cargo xtask check
```

runs everything CI runs.

```bash
cargo xtask gate <stage>
```

says what a stage's gate still needs.

It is not file-compatible with LMDB, and it is not a server or a SQL engine.

Licensed under either of [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
