# elmdb on the kernel

Who the kernel is first built for: what elmdb needs of it, what elmdb paid for LMDB's interface, and what each of its
layers becomes. elmdb had a first engine on LMDB and then a rewrite on LMDB, and moved onto the kernel once, after that. [design.md](design.md) is the kernel itself; the stages named here are
[plan.md](plan.md)'s.

## Verdict

Build one storage kernel that elmdb owns end to end, alone, while elmdb's rewrite lands on LMDB. Then re-make elmdb on the kernel's native primitives. The kernel is never put under the rewrite's storage interface, so the rewrite waits for nothing and the kernel is fitted to nothing of LMDB's.

The kernel keeps what LMDB gets right: a copy-on-write B+tree, read through `mmap`, one writer at a time, many processes on one file. It adds five things LMDB's interface cannot give, and each one deletes a layer elmdb builds by hand today.

| Kernel primitive | What it is | What it replaces in elmdb |
| --- | --- | --- |
| Commit journal | A small append-only file. A commit is durable when its journal record is. The data file is checkpointed in the background | The sync sidecar file, durable pins, grouped mode, `acknowledgeRestore`, the `commit_log` tree, the cross-process catch-up window |
| Stamped, summarized trees | Every page records the commit that wrote it. Every branch entry carries its subtree's entry count, and optionally a registered summary (min, max, exact integer sum, block-max) | Selectivity guesses in the planner, O(n) counts and offsets, the in-memory invalidation tiers, hand-rolled covering sums |
| Tracked reads | A read transaction that records every key range it touched | Per-operator `ReadSet` capture in the query engine, top-k watermarks, the proof burden that no read path forgot to record |
| Big immutable values | Values of any size, streamed in, stored in contiguous extents, read in place | The 4 KiB blob spill, posting-list bucketing, the sub-DB slot pool, a separate segment-file format |
| Output gate | Every commit returns a sequence number and `durable(seq)`, which answers durable, or lost when a recovery after a failed sync lost the commit; a gate drops or makes again what it held for a lost one | Strict versus grouped as a mode the caller must choose correctly |

On top of those, elmdb's heavy indexes (text, trigram, vector, rank) stop doing their expensive work inside every commit. A commit adds a few small keys to the index's delta tree, a background maintainer folds deltas into immutable segments, and reads merge the two, so text results stay exact at every snapshot.

Writes go down through one path and end at a journal record. Reads come up from the data file in place. Changes reach watches from the journal and from the tree's own stamps, not from code that mirrors the tree.

## What elmdb needs

elmdb is a small-data, many-small-commits, several-process database. apack's production file is 292 MB with 68.6k entities, written one step at a time. The design is sized for that, not for terabytes.

This census covers elmdb's first engine, its rewrite on LMDB at `367829c4`, and the consumers: apack-state, apack-link and the app's monorepo.

| Need | Evidence | Today |
| --- | --- | --- |
| Many small commits, cheap and durable | apack-state commits once per step that wrote. A streamed reply commits about 41 times in 10 s | The rewrite, strict: 91 commits/s, 10.1 ms median. The first engine: durable up to 1 s after commit. apack-state lists "a step that must be on disk before it answers" as not built |
| Nested units, synchronous, undone by a throw | apack-state nests three deep: step, handler, repository command | An LMDB nested transaction plus four cloned delta batches per level |
| Several processes on one file | The app's API process writes; `apack db` and backups open beside it; agents are subprocesses | A killed writer blocks all writers on macOS |
| Hearing other processes' commits | The app calls `onFoundElsewhere` and `changedElsewhere`, debounced 250 ms; a refresh costs 148 ms at 11,000 notes | The first engine had a FIFO wake. The rewrite has none; the host polls |
| Live queries that never miss | One watch site serves every window; apack-state holds a step's output until its views show it | Read sets recorded by each operator; three in-memory tiers; a 4,096-commit window across processes |
| A change feed with cursors | The SDK's projections read `changedSince` 500 at a time and store their cursor in the same unit | The first engine had it. The rewrite reserves the storage and exposes no API |
| Large, growing values | `Message.blocks` was 141 MB in 7.5k rows before the app made a block a row of its own; a field may reach 64 MiB; replies are streamed into a text that carries a text index and a trigram index | Rewritten whole on every change; spilled past 4 KiB; reading 16 MiB cost 2.68 GB at the JS boundary. The app works around it: what a reply streams is written as segment rows linked to the message and folded into its text every 32, so the text and its indexes are written about eight times a turn and not at every flush |
| Search committed with the data | BM25, prefix, phrase, trigram, fuzzy; vectors from 10k to 2M chunks; 197 relation-traversal call sites; rank | Every index is updated inside every commit: 1.3 to 1.8 ms per text-indexed write |
| Counts, offsets, aggregates | `count`, pagination, sum, min, max, group-by | The planner stores no statistics; most counts iterate; `after` is never turned into a seek |
| Backup, restore, reset and bulk load while open | Backup screen; `replaceWith`; `reset`; `bulkLoad`; dump and load | The rewrite keeps backup, dump and load and drops the rest |
| A file that stays small | The first engine recorded 1,330 MB of file for 526 MB of data, and an idle reader growing a file 32 times over | 905 B per note against SQLite's 185 B; the file never shrinks |
| An open that needs no human | A power cut must not need `acknowledgeRestore` to proceed safely | The rewrite reports and waits; grouped mode may not open at all |
| Seven targets and a sandbox | macOS and Linux (glibc, musl) on x64 and arm64, Windows x64; the macOS App Sandbox; read-only mounts | Named semaphores on macOS; read-only mounts refused |

Stated future needs the design should leave cheap:

- **Durable outbox and kept state.** apack-state's deferred docs want what a step says, and each state's data, written as rows in the step's own unit.
- **Idempotency keys with expiry**, from apack-link's deferred remote-windows note.
- **Incremental views and incremental backup**, both designed in elmdb's roadmap and waiting on a measured cost.
- **Optimistic units that span an `await`**, designed in the first engine's roadmap.
- **A third database in a worker thread** for the code index: about 636,000 keys and a 500 MB budget.
- **One commit across two databases.** The app keeps run history in a second database, and apack-state's plan notes that LMDB has no first phase for a two-phase commit.

## What today's stack pays for LMDB's interface

Most of the rewrite's storage-facing code exists to work around something LMDB's interface doesn't offer. Each row is a workaround read in it at `367829c4`, and the kernel primitive that makes it unnecessary.

| LMDB gives | So elmdb carries | With the kernel |
| --- | --- | --- |
| Keys up to 511 bytes | A long-value partition in the value index (caps at 448 and 502 bytes). One long entry makes every equality and range scan that partition and turns off the ordered, covering, sum and group-by fast paths. Sort keys cut at 240 bytes with ties settled by re-reading rows. Terms over 128 bytes dropped | No key limit; the partitions go |
| Large values rewritten whole, in contiguous runs | A 4 KiB blob spill, a 16 KiB row cap, a vector quantization chosen to dodge overflow pages | Big values, read in place, appended in place |
| No counts or summaries | 256-key posting buckets with promote and demote rules. A planner with no statistics. Counts that iterate. A block-max search that scans every block header of a term before it starts | Counts and summaries in every branch entry |
| A fixed table of tree handles | A pool of 480 reusable slots, a slot-swap routine, a publish gate, re-opening handles when another process changes the schema | A catalog tree; drop and swap in O(1) |
| A fixed map | The map gate, `grow_map`, retry loops at six call sites, adoption of another process's resize. Hooks can't be re-run, so a full map surfaces as an error | One reservation, never remapped |
| No ordering without a sync per commit | The durable pin, the sync sidecar file, boot ids, `acknowledgeRestore`: 1,378 lines in `durability.rs`. No bound on retained pages | The journal and checkpoints |
| Sync under the write lock, twice | 91 strict commits a second. Group commit only among threads of one process | One sync per group, outside the lock, across processes |
| Nested transactions at about 3 MiB each | A nested transaction per `transact`, per hook round and per group-commit member | Undo marks |
| No report of what a commit wrote | The engine keeps before and after rows; invalidation recomputes index keys from them; a 1,024-entry ring in memory and a 4,096-commit JSON log on disk, trimmed on every commit | Dirty ranges in the journal; stamps in the tree |
| No range delete. A drop is of a whole database, walks its branch pages under the write lock, and its leaves too where values overflow | Key-by-key trims and purges | `delete_range`, and a drop that queues a root. A tree of small values already drops fast in LMDB: a million entries in a fraction of a millisecond, in a trial. What the kernel adds is the range |
| Semaphores for the write lock | The macOS dead-writer wedge; closing databases at exit so named semaphores don't leak | Kernel-released file locks |
| A reader table behind a lock | A fresh read transaction per read, taking two locks and a `get` | One atomic store |
| Borrows that end at the next write | Fifteen copy-out sites in projections; collect-then-delete loops | The same rule, but range operations remove most of the loops |
| No scratch space | `check()` rebuilds into an in-memory map whose cursor copies the whole map each time it opens | Scratch trees |

## elmdb on top

When there is no elmdb metadata, an opener must distinguish an empty database from another application's
database. `Snap::has_user_trees` answers that question for a committed snapshot. Under the writer, read the
metadata again in case another opener initialized first. If it is still absent, initialize only when
`Tx::started_with_user_trees` returns `Ok(false)`. Even an empty named tree or a feed cursor tree counts.
The kernel's epoch history alone is safe because opening and taking the writer can create it on an otherwise
empty database.

Each elmdb layer gets smaller, and its hot path changes shape. This is a sketch made before elmdb was built on the kernel. elmdb's own design replaces it layer by layer.

| Layer | What it becomes | What changes algorithmically |
| --- | --- | --- |
| `elmdb-storage` | A thin trait over trees, transactions, savepoints and tracked reads | The durability gate, map gate, pins, sidecar and slot pool are deleted, not ported |
| `elmdb-engine`: rows | Fields laid out so one field is read without decoding the row. Large fields are big values with an `Append` op | A single-field read stops decompressing the whole row (4.02 µs in the rewrite against 1.11 µs in the first engine). A streamed reply writes its new bytes, not the whole text again |
| `elmdb-engine`: commits | Primary rows plus synchronous indexes, then one journal record | Auto ids come from a namespace explicit ids can't use. `commit_log` is gone. `changedSince` and cursors return, backed by the journal |
| `elmdb-engine`: graph | Adjacency entries already hold the far node and weight | A walk stops fetching the relation row per edge. Degree is `count(range)` |
| `elmdb-projections`: value, unique, order | One key per posting: field value, then entity key | No buckets, no long partition, no cut sort keys. Unique on any kind is insert-if-absent on a canonical hash |
| `elmdb-projections`: text, trigram, rank | A delta tree plus materialized segments | A text-indexed write adds a few small keys where it rewrites posting blocks today (1.3 to 1.8 ms) |
| `elmdb-vec` | Graph and quantized vectors in an aligned segment; a small delta scanned directly | A neighbour fetch is offset arithmetic, not a `get` of a 1.7 KB node. A back-link stops rewriting a whole node |
| `elmdb-query` | Plans from exact range counts. Read sets from the tracked transaction | `count`, offsets and `after` become seeks. Min, max and integer sum read summaries. Intersections leapfrog cursors and skip by summary. Float sums use exact summation, so every plan gives the same bits |
| `elmdb-invalidation` | An interval index stabbed by dirty ranges | The tiers, the commit ring and the catch-up window are deleted. Cross-process watches work with no host polling |
| `elmdb` facade | `transact`, `durable(seq)`, incremental backup, restore and reset as commits. Optimistic transactions, if it wants them, are elmdb's to build from a tracked read and compare-and-put | Load builds trees bottom-up at full fill |
| `elmdb-node` | Binary results; wake built in | One copy per result. No semaphore cleanup at exit |
| `@elmdb/ears` | One watch pump per handle, owned by the binding | Two engines on one handle can't unregister each other's watches |
| apack-state | `transact` unchanged | It can hold what a step says until `durable(seq)`, which is the output gate its plan defers, and drops what it held for a step `durable` answers lost, as a step that never ran. Outbox rows and kept state cost one journal append |

Two effects on size: prefix compression, full-fill loads and the end of bucket overhead attack the rewrite's 905 bytes per note; hole punching and the vacuum let the file shrink.

## What gets deleted

The measure of the move is how much of elmdb stops existing. Line counts are from the rewrite on LMDB at `367829c4`.

| Deleted | Size | Replaced by |
| --- | --- | --- |
| `elmdb-lmdb`, and the C library under it | 4,784 lines of wrapper with the only FFI in the workspace; 11,533 lines of `mdb.c` | The kernel |
| `durability.rs`: sidecar, pins, boot ids, recovery classes, `acknowledgeRestore` | 1,378 lines | Journal, checkpoints, one recovery procedure |
| Map gate, `grow_map`, resize adoption, map-full retry loops | Six retry sites plus the gate | One reservation |
| Slot pool, slot swap, publish gate, handle re-opening | 164 lines in `slot.rs`, plus call sites | The catalog tree |
| `commit_log` and its per-commit trim; the in-memory commit ring | A JSON put and two trims on every commit | The journal |
| The invalidation index in `elmdb-invalidation`: tiers, commit ring, cross-process catch-up. The watch scheduler stays | Part of the crate's 6,637 lines | An interval index over tracked read sets |
| Per-operator read-set recording and top-k watermarks in `elmdb-query` | Spread through the executor | Tracked reads |
| Blob spill, the long-value partition, cut sort keys, posting buckets | About 160, 150 and 70 lines, plus the bucket rules | Big values, unlimited keys, counts |
| The plan cache | 384 entries that execution doesn't use | Exact counts make planning cheap |
| Semaphore cleanup at exit; the macOS `posix-sem` build feature | `exit.rs` paths | File locks |
| The OpenLDAP licence notice and the C toolchain in the build | Per-platform notices | Pure Rust |

The three rules in elmdb's `CLAUDE.md` that exist to contain LMDB (one LMDB crate, commits through one choke point, sync primitives by policy) become properties of the kernel's API instead of checks in `xtask`.
