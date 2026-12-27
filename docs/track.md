# What is left

The work that is left, in the order it is to be done, and for each piece what is wrong, what to change, what must
be there before any code, and what closes it. [plan.md](plan.md) is the record of what was built and decided;
[design.md](design.md) is what is being built; [claims.md](claims.md) is what each gate still needs. This file is
neither: it is the list to work from, and a piece that lands is cut down here to one line under
[Landed](#landed) in the change that lands it.

Read [How a piece is worked](#how-a-piece-is-worked) once, then take the first piece under
[The order](#the-order) that is not landed and not somebody's already.

## Who does what

One writer for each area, so two changes never meet in one file. A piece names its writer by the area it is in.

| Who | Writes | Does not write |
| --- | --- | --- |
| The kernel's writer | `crates/kernel`, `crates/format`, `crates/sys`, `crates/hardwood` (the door), `crates/models`; `docs/design.md` and `docs/plan.md` for what those change | Checks, workflows, the measure crate |
| The reviewer | `crates/checks`, the simulated system, `crates/probes`, `fuzz/`, `crates/exemplars`, `crates/measure`, `.github/workflows`, the mutants' files; reviews every pull request, dispatches its mutant run, merges it | Kernel, format, door or model code |
| The measurer | Readings on a branch as it stands, before and after each piece; the review of a design before it is modelled; `hardwood_sys::crc32c` | Kernel, format, door or model code |

Nobody merges a pull request of their own, and nobody pushes to a branch that is another's.

**A test for a gap is written by whoever found it.** The reviewer and the measurer write pull requests that touch
only `crates/*/tests` and `crates/checks`: a new file, or cases added to a file that is on master and in no open
pull request. A test that needs something new of the kernel (an accessor, a hook) is sent to the kernel's writer
with what it needs. The description names the plant or the crafted input each test fails on, and a `// holds:`
mark goes only with a test a plant of its claim fails. The kernel's writer reviews and merges them.

**The read path gets a writer of its own once the kernel is split** (decided 2026-12-09). When W1, W2, W3, R1 and
the two loop bounds are on master, the kernel's writer moves `crates/kernel/src/tree.rs` into a module for each
path in one pull request that changes no behaviour, and from then the measurer writes R3 to R9 in the read
modules and the kernel's writer keeps the rest. The reviewer reviews both. A design of the measurer's is read
before it is modelled by the kernel's writer, and one of the kernel's writer by the measurer, as now. Until
that pull request merges there is one writer of the kernel.

## What a piece has to be

A piece is done well when its cost is known before it is run and cannot quietly come back.

- **The cost is a count first.** Every operation the piece touches says what it costs as a count of what costs:
  pages read, pages written, calls to the system, sums, hashes, allocations, each as a function of what it is
  given (the keys, the tree's height, the pages changed) and of nothing else. Not of the database's size, the
  file's length, the commits since a checkpoint or the readers open, unless the piece says why it must be.
- **The count is asserted, and the time follows from it.** A check holds the count on a simulated system that
  counts its calls, so a change that adds a page read fails a test and not a reading weeks later. The piece
  says the figure it expects before it is measured, as the count times what each thing costs, and a reading
  that does not agree is a finding about the count.
- **Every bound has its reason beside it**, and a check that holds the margin by a number.
- **Nothing is right by being run a great deal.** What two processes or a crash can see is a model's; what is
  kept as it changes is held to its definition; a refusal is reached by a crafted input; a loop ends by a range.

The steps below are arranged so that the easy way through a piece is this way: the order makes the model, the
failing check and the plants come before the code can be called done, and nothing in it waits on one machine.

## How a piece is worked

Every piece below is worked the same way. Do the steps in order and do not skip one because a piece looks small.

1. **Read the piece whole**, and the parts of design.md it names. If what it says is wrong no longer matches the
   code, stop and say so in the pull request that would have done it: the piece is corrected here first.
2. **If the piece is marked *protocol*, the model comes first** (`crates/models`, one file a model). A protocol is
   anything two processes, or a process and a crash, can see part-way: the lock file's words, the journal, reader
   slots, the chain of space pages. The model has a field in its `Protocol` for each rule the piece adds, a
   property the rule keeps, and a test that turns the rule off and asserts that property broken. A property no run
   can break is a defect in the model. The model is a pull request of its own, or the first commit of the piece's,
   and it is reviewed before the code is written.
3. **If the piece is marked *bookkeeping*, the old computation stays as the definition.** What is kept as it
   changes (a total, a list of changes, an undo list) is held equal to what the old code computes whole, at every
   commit. Where the kernel can say it of itself, that is an assert in the kernel compiled only where debug
   assertions are, so every simulation, fuzz target and check of several processes drives it, a recovery and a
   checkpoint's release with the rest; and a run drawn from a seed beside it that asserts it reached what the
   piece names as hard (a commit refused, a mark rolled back, a tree dropped, the chain begun again). Where the
   kernel cannot say it of itself, it is a check in `crates/checks`. The old function is kept for that and called
   nowhere else. Such an assert reads memory only, and changes none of it: no cache's order or contents move
   for it. Where the old computation would ask the system (read a page, measure a file), the assert does not
   compare there, and the piece says how often that is: a debug build that asks the system what the built one
   does not, or keeps other pages than it keeps, is another program, and it is the debug build that every
   simulation and every check of a death runs. The piece's check of this is one drive run with the assert on
   and with it off, giving the same calls to the system in the same order.
4. **Write the check that closes the piece before the code, and see it fail on master.** Each piece names its
   claim, and the count it comes to ([What a piece has to be](#what-a-piece-has-to-be)). The check carries
   `// holds: <claim>` above it, in the directory that is its kind of evidence
   ([repository.md](repository.md)), and `cargo xtask claims --write` then moves the claim to held in claims.md. A
   check that passes before the piece is built checks nothing.
5. **Change only the files the piece lists.** If it cannot be done without another, the piece is wrong or the
   other file's writer does that part: say which in the pull request.
6. **Plant mutants by hand in the new lines** before asking for review: one plant for each line that decides
   something (a comparison, a bound, a branch taken or not). Commit first, plant, run the tests that should catch
   it, and reverse the edit by editing; never by `git checkout` or a stash. The pull request's description lists
   each plant and whether it was caught, and says of each that was not why no test can tell. Two kinds no
   mutant run finds are done here by hand. **Every refusal the piece adds is reached by a crafted input**, and
   a plant that removes the refusal fails that test: cargo-mutants never deletes a `?`, and a test can reach
   the same error by another read. **Every loop ends by a range or a counted bound** with its reason: a
   comparison that ends a loop, changed, spins, and a mutant run then calls it caught or timed out by which
   test fails first, so no whole run is reliable while one stands (#272, #278).
7. **`cargo xtask check` passes in CI.** Mutant runs, Miri, the whole test run and every reading run there and not
   on a shared machine. On a shared machine a run is short and bounded, and the others are told before it starts.
   Before a push, on the machine: the changed crates' tests, the formatter, clippy and `cargo xtask claims
   --check`, and `actionlint` where anything under `.github` changed: a workflow that does not parse runs no
   check, and a head with no checks is not green (#291). Nobody reads a head, dispatches its mutants or merges
   it until its CI is green.
8. **The same change updates the documents**: design.md where the design now says something else, plan.md's
   [Owed](plan.md#owed) entry for the piece taken out or cut down, a row in plan.md's Decisions where something was
   decided, the ledger if a claim was added or reworded, and this file. Where `docs/notebook.md` is in the tree,
   it gets the piece's entry in the same change: what it was before, what it is after, what was not expected,
   and anything believed along the way that was wrong.
9. **It is merged when it is green on three and read as right** by someone who did not write it, by whoever
   reads it last, the reviewer or the measurer: `gh pr merge --merge --match-head-commit`, after a review
   comment, never a squash, never a force-push, never on a red check. The reviewer dispatches a mutant run over
   the files and functions it touched when the pull request opens, and again over the files a push moves, and
   the run does not hold the merge: runs of an hour and more behind a queue held fifteen pull requests open on
   2026-12-09, each going stale under the others' merges. A survivor is answered in a follow-up, killed or let
   stand with a why, and **the writer's next piece in those files is not merged until the last one's survivors
   are answered**: so the gate is kept and nothing waits in line for it. A survivor that shows the code does
   something wrong is a defect, fixed first or the merge reverted.
   - **Four open at the most.** Nobody opens a pull request while four of their own are open: finish, merge or
     close one first. A pull request that waits on another piece is not opened until that piece is in.
     The one exception: a fix for a defect that stops another repository from taking hardwood (issue 337, the
     link on musl, was the first) opens whatever the count, and is read ahead of what waits.
   - **A throwaway is closed the day its run is read**, with the run's number in what it was for.
   - **A pull request that conflicts is the writer's next thing**, before new work: a conflict left a day is
     three merges later.
10. **The measurer reads it** once it is on master: the figures the piece names, beside the ones before it. A
    figure that did not move as the piece said is a finding, and the next piece waits for it to be explained.

**A piece is cut from master and targets master.** One that needs code in an open pull request may sit on it, one
deep and never two; it is reviewed and its mutants run there, and it merges after its base, with master taken in
and the files that moved run again. A piece that does not need another's code is never put on it.

**A rule changed in review goes to the model first**, then the code.

**A gap that changes no behaviour does not hold what is built on it.** Once a reviewer has written that the code
is right (a mutant no input can tell, a refusal that is correct and untested), its test lands as a pull request
of its own, before the next whole run started by hand. A defect holds, and so does a survivor nobody can yet
call right or wrong.

**A number is a record.** The figures in this file were read by a scratch program on one Apple M-series machine
under load, as processor time on the thread, at `kernel/space-log` with `kernel/record-and-spill` merged
(2026-12-08). They size the work and decide its order. They are not readings of record: those are the runner's
(`readings.yml`), in `records/`, and a claim of speed is held by nothing else.

## Where it stands

2026-12-21.

**Gates.** All six stages have passed. Stages 2 to 4 passed at `c78a152d` (49910918436, 2026-12-16).
At `daedc233`, [Stage 5 passed on all three systems](https://github.com/apackdev/hardwood/actions/runs/50686554421).
The [whole run started by hand](https://github.com/apackdev/hardwood/actions/runs/50690157950) at that commit
passed all 94 jobs. [The plan](plan.md#where-it-stands) links to elmdb's acceptance of the API and format.

**The mutants.** Across 80 shards the whole run caught 5,880, missed 143 and timed out on 28. Another 691
could not compile. The misses and timeouts matched all 145 names in [the list](../mutants/let-stand.txt),
including their counts. Six names came off the old list and two counts fell. No exception was added.

**Earlier runs.** All of the format's and the kernel's were run at `60a699b6` (49775522382, 2026-12-16): 151 names
missed or timed out on, each let stand with why, and none besides. One more was let stand and caught, and is off the
list. The run at `c78a152d` missed the same 151. Of the mutants run at `3d916942` the day before (49631456604), eight
came out otherwise at `60a699b6`, each missed then and caught by a test written between the two. The reasons given for
ten mutants were wrong, and those are off the list.

- Two the run at `3d916942` caught, their entries written from a run of before the tests that do. `is_believed` answering no fails
  three tests of `store.rs`, in six runs of six. The `==` of `found` fails the read-only open's (`unlocked.rs`), which
  holds the records folded one at a time to the whole reading.
- Three the reviewer of #473 found, with a test for each: whether a commit is durable would wait behind a write another
  process holds open, a leaf left one row of three eighths of a page would be joined and cut back where it was, and a
  tail put back to the end of the last segment would have it synced.
- Four found by going over the rest for what those showed, an "equivalent" that makes one call more. A close with
  nothing to do would sync the data file again, and poison the session for everybody if that were refused; it would
  append a vouch; a write given up before any of it was appended would have a segment synced; and a read-only open would
  say the wrong checkpoint is held before one taken twice of the same commit, which the reason said never is.
- One the run at `60a699b6` caught. How far this process wrote, said further on than it is (`Journal::write`), has a
  write given up before any of it was appended zero the rest of its segment and sync it. The test written for that
  write kills this one too, and nobody had tried it against the rest of the list.

**The claims of speed.** `speed.step-and-reply`, that the step and the reply are faster than LMDB's both made
durable and with nothing synced, is withdrawn (2026-12-14, the owner's decision; the ledger has why, and
[LMDB's own calls counted](#the-write-path) the reading under it). Two claims are in its place.

| Claim | Stands | What is between it and held |
| --- | --- | --- |
| `speed.durable-commit-faster` | Held by its record: 0.45 of LMDB's time alone, 0.38 from four processes | Nothing |
| `speed.reads-no-slower` | **Held by its record** (2026-12-11, `records/speed.reads-no-slower.md`): on the runner at master `e33edcf`, R7 to R17 merged (run 48827772442, load 0.58 on 3 cores), at the median a point read in a snapshot 0.89 of LMDB's, a snapshot around each read 0.56, a count 0.02, a scan of 100,000 rows 0.94. On the runner after #256 they were 6.31, 22.8 and 3.35 times LMDB's, and at `4562723`, before R9 to R17, a point read was 1.5 times and a scan 1.77 (run 48825788202) | [The read path](#the-read-path), R1 to R18 |
| `speed.step-and-reply-durable` | **Held by its record** (2026-12-15, `records/speed.step-and-reply-durable.md`): on the runner at master `4658e11` (run 49486406202, load 0.72 on 3 cores), at the median a step made durable 0.32 of LMDB's, a reply as the app writes one 0.17, a reply appended to 0.24 | Nothing |
| `speed.step-and-reply-unsynced` | **Held by its record** (2026-12-15, `records/speed.step-and-reply-unsynced.md`), which is no more than two and a half times LMDB's, the measurer's figure: on the runner at master `4658e11` (run 49486447054, load 0.67 on 3 cores) a step 1.77 of LMDB's, the app's reply 1.78, a reply appended to 1.76. Three runs more at the same commit read a step at 1.64, 1.37 and 1.42, the app's reply at 1.74, 1.98 and 1.88, and a reply appended to at 1.79, 1.62 and 1.60 (49486406202, the durable record's own, 49486467596 and 49501880928). So with nothing changed but the runner a step moves by 30 parts in 100 of itself, the app's reply by 14 and a reply appended to by 11. The most each has read with its own movement on top is 2.29, 2.25 and 1.99, so the bound has room and is not brought down (#465). Pages written through the map and W26's second part, which would bring the three down further, are refused (the owner, 2026-12-15; [not-building.md](not-building.md)) | Nothing |

What is open and what is running are not kept here: `gh pr list` and the runs are the record of those. This file
changes when a piece lands.

## The bounds

What each operation may grow with is in design.md, [What each operation costs](design.md#what-each-operation-costs),
and is four claims of stage 5. Each is counted on the simulated system and never timed.

| Claim | Says, in short | Closed by |
| --- | --- | --- |
| `cost.run-by-what-it-changed` | The work of any run of commits is bounded by the pages and rows they changed, never by the file, its free extents, what waits, or rows left alone, and the space's chain whole once. It stands where `cost.commit-by-what-it-changed` stood, withdrawn in W6 (#368): a commit that begins the space's chain again writes the chain whole, so that one commit's work grows with the free extents, and the bound holds over a run | W1, W2, W3, W5, W6; its check is #377 |
| `cost.page-written-once` | Each page written no more than once at each spill and once at the commit, summed as often as written; a run of pages in one call | W2, W3 |
| `cost.write-begins-without-a-listing` | No listing of processes unless one attached or went | W4 |
| `cost.snapshot-opens-nothing` | A snapshot opens no file and maps none | R1, R4 |

What a store that readers share may remember of a page is not among them. It is decided by R1's model, and its
claim and design.md's words for it come in R1's own change.

**How a bound is checked.** The same change is made twice on the simulated system, in two databases that differ
only in what the bound says must not matter (few free extents and many; a leaf of few rows and of many; a
directory of few files and of many), and what was counted is compared. Two kinds of count:

- **What the system was asked**, counted by the simulated system: opens, listings (`System::others`), writes and
  their bytes, sums (`File::crc32c`, once #256 is in), syncs. The reviewer adds the counts to the simulated system
  where it has none.
- **What the kernel did**, counted by the kernel beside `Store::pages_read`: pages copied out, pages summed, rows
  hashed, free extents looked at. The kernel's writer adds each count in the piece that needs it, as a plain
  number that is read and never acted on.

## The floor

The floor of an operation is the least work the design can do for it, written as counts: pages read, pages
copied, pages turned into rows, pages written, sums taken, allocations, calls to the system. An operation is at
its floor when a test asserts those counts and its time beside LMDB follows from them. Every piece of the write
path and the read path from here is judged by the count it moves in this table, and by the time second.

**Where the counts are from.** Counters added to a copy of the kernel, the system layer and `crates/measure`,
never pushed: every `Store::page` call and every copy out of the file, every page turned into rows
(`Db::load`), every page `left()` reads again, every page placed and put out and the calls it went in, every
call the system layer makes by kind, the allocator, and beside it what each LMDB transaction freed, read from
its free database. Writes on master `33b5a49`, reads on #365's head `a82c76a`, 2026-12-11, on a real machine
under load (20 to 80 on 10 cores). Counts do not move with load; the times in this section were taken loaded and
are for their shares, and the times beside LMDB are the last taken in one sitting with it. A read's keys are
drawn at random over a million rows.

### Reads

LMDB's pages are 16 KiB here and its tree of 1,000,000 rows is 3 levels; the door's are 4 KiB and its tree is 3
levels under the catalog's root.

| Operation | LMDB | The door today | The design's best | Time: today, and at the floor |
| --- | --- | --- | --- | --- |
| A get inside one snapshot | 3 pages searched in the map; nothing copied, allocated or summed; no call | 4 `Store::page` calls; **1.78 pages copied** out of the map (7.3 KiB); 2.92 allocations (each copy, the value); no sum, no call | 4 calls; 1 page copied, the leaf, where it is not kept; 2 allocations | 2.2 µs against 1.4 (1.58). At the design's best about 1.3; **above LMDB's** |
| A get with a snapshot of its own | The same, and one allocation for the transaction | 6 calls; **2.78 pages copied**, the root at every begin; **8.96 allocations** (13 KiB); one read of the clock | 4 calls; 1 page copied; 2 allocations; nothing read or allocated to begin where nothing was committed since the last begin | 3.6 µs against 2.4 (1.47). About 1.2; **above LMDB's** |
| A snapshot begun and ended | One allocation; the reader's slot written | **1 page copied; 3 allocations** (4.9 KiB); one read of the clock | Nothing copied or allocated where nothing was committed; the reader's slot written; one read of the clock | 1.2 µs loaded today, 0.3 at the floor |
| A scan, a row of 100,000 | A cursor's step; the harness copies the key and the value out, 2 allocations | **4.03 allocations** (289 bytes): each leaf turned into rows, then each row copied out | 2 allocations through `scan` as it is; none through a closure | 3.2 times LMDB's. About 1.2 as it is, under 1 by closure |
| A count of 100,000 | 100,000 steps of a cursor over some hundreds of leaves | 8 pages copied, **6 turned into rows, 1,173 allocations** | 8 pages copied, none turned into rows, no allocation | 0.09 of LMDB's already; less at the floor |
| A get through `ReadOnly`, a read each, no writer | No such thing | As a get inside a snapshot, and **3 fstat and 3 pread** a read, the check of the journal. Where the writer closed with no record saying its last commit was synced, **8 fstat, 8 pread and the whole segment read again, 1 MiB allocated**, every read | One call or none: D2b's cheaper check | 5.3 µs loaded, 2.1 inside one read; 52 µs after such a close |

What is over the design's best, and what closes it:

- **A branch copied at four gets in five.** A reader keeps 256 pages, the one read longest ago going first, so
  the leaves of a tree wider than that push its branches out, and a get copies a branch again. Branches kept
  apart from leaves: **R11**, #369. Count: gets over a tree wider than what is kept copy no branch.
- **The root copied at every begin, and six allocations around a get with its own snapshot.** R7 forgets the
  root before a begin reads it, since nothing says what the page at its number is. The commit's number says it:
  a begin whose slot holds the commit the reader before it read takes that reader's tree whole. **R12**, built
  on `kernel/begin-at-the-same-commit` and not asked for reading until `reclaim.rs` holds its rule. Counts: a
  begin with nothing committed since copies no page and asks the allocator nothing.
- **The journal read again from its start at every `ReadOnly` read**, after a writer that closed with its last
  commit's sync said by no record. **D2c** (#366 is its model) is the record; D2b is the three calls that are
  left.
- **Rows built by a scan, a count and a rank.** **R8**, after W5's `cells.rs`. Count: `Db::load` is not called
  under a snapshot.
- **A row copied twice by a scan.** **R9**, with E3's read by closure. Count: allocations a row.

What is over LMDB's at the design's best, and the change that would close it (plan.md, Open questions):

- **A leaf copied to be searched.** design.md has a page whose structure a read walks copied out of the map
  whole. LMDB searches it where it lies. The reading is done (plan.md, Open questions, and the table of what was
  tried, below): the copy is 0.29 µs of a get's 1.69, and without it a get is at LMDB's. The map's guard is one
  copy, and a search can be made of copies of what it touches, so the rule that nothing holds a reference into
  the map stands. **R13**: a believed leaf is searched by copying its slots and the cells the search looks at,
  under a kilobyte for four. Count: bytes copied out of the map a get. It rests on `cost.page-written-once` and
  on a held commit's pages not being given out, which is the rule of design.md's Free space. Built and read
  (R13, below): 396 bytes a get, and a get at 1.13 of LMDB's from 1.45.

### Writes

What elmdb asks of a store for one commit of the trace, and what each store does for it. The acts are the same
on both. LMDB's pages are 16 KiB and the door's 4 KiB, so the door touches more pages for the same keys.

| Operation | What is asked | LMDB | The door today | The design's best | Time: today, and at the floor |
| --- | --- | --- | --- | --- | --- |
| A step, nothing synced | 50 gets, 32 puts, 10 packs at zstd level 1, in 40 units, over 7 trees | 31 pages of 16 KiB copied, changed where the copy lies and written again (0.5 MiB); none turned into rows; no sum; its meta page | **48 pages turned into rows** (28 leaves, 20 branches); **173 `Store::page` calls**, 52 of them copies; each node built twice, once to count; 46 pages placed, 47 put out **in 23 calls**; **27 fstat**; 24 pwrite (197 KiB); a lock, an unlock, a wake | 46 pages copied once each, changed where they lie, summed once; none turned into rows; 46 `Store::page` calls; built once; put out in as many calls as the free space has runs for them; no fstat | 1.66 ms against 0.60 (2.78). About 0.5 ms: at LMDB's |
| A step, durable | The same, and durable | The same, and two syncs | The same, 51 pages in 17 calls, and one sync | The same, and one sync | 8.4 ms against 10.3 (0.82) |
| A reply flush as the app writes it | 192 gets, 128 puts, 43 deletes, 5 walks, over 7 trees | 81 pages copied, changed and written again (1.3 MiB) | **123 pages turned into rows** (73 leaves, 50 branches); **410 `Store::page` calls**, 224 copies; 120 placed, 125 put out in 31 calls; 35 fstat; 32 pwrite (513 KiB) | 120 pages copied once, changed where they lie, summed once; 120 calls | 6.25 ms against 0.61 (10.2). About 0.9 ms: **above LMDB's**, by the acts and the record |
| A reply flush, the text put whole | 3,500 gets, 3,000 puts, 500 deletes: the text's indexes | 1,300 pages copied, changed and written again (20 MiB) | **2,370 pages turned into rows**; 7,060 calls, 4,690 copies; 2,400 put out in 610 calls | 2,340 pages copied once | 121 ms against 11.8 (10.3). About 15 ms: **above LMDB's**, by the acts |
| A reply flush by append | One append, one tree | No such thing: a get and a put of the whole | **4 leaves turned into rows**; 18 calls; 6.1 pages put out in 3.2 calls; 7 fstat | 2 leaves and the value's last page copied; 5 pages put out in 2 calls | 113 µs loaded, 90 of it the commit; LMDB's flush as the app writes it is 0.61 ms (0.18). About 40 µs |
| A durable commit, alone | One put | A write, the data file synced, a slot written and synced: 2 syncs | 1.15 syncs, 5.8 pwrite, **10.7 fstat**, 2.5 locks | 1 sync, 2 pwrite, 1 lock | 4.06 ms against 7.95 (0.51) |
| A durable commit, four processes | One put each | Each its own 2 syncs, one at a time | 0.34 to 0.44 syncs a commit: a sync carries 2.5 commits; no process gives up on the sync lock | 0.25 syncs a commit: one sync carries all four | 6.1 ms against 29.9 (0.20), 586 commits a second against 132, loaded |

**Where a commit's time goes today.** A reply flush as the app writes it, by share of `Db::commit` (the step
agrees but for the calls that write, which moved between phases and are to be timed quiet):

| Part | Share | For a page of the commit, loaded |
| --- | --- | --- |
| The pass that writes: every node cut, laid out and summed | 42% | 11 µs |
| `left()`: what the commit stops using, each old page read again | 22% | 6 µs |
| The counting build | 11% | 3 µs |
| The calls that write (`put_out`) | 8% | 2 µs |
| `reclaim_before` | 4% | |
| The join | 3% | |
| The chain's pages, the runs taken | 3% | |

So a page of a commit costs the door about 27 µs loaded, against a floor of a copy, a change and a sum, about
2 µs; LMDB's flush is 7.5 µs for each of its pages, four times the size. Inside the write and before the commit,
a get costs 3.3 µs, a put 4 µs and a delete 14 µs, loaded: the 363 acts of a flush are 1.7 ms of its 6.25, and
at a get's floor they are about 0.5.

What is over the design's best, and what closes it. Each is a finding sent to the kernel's writer with its count:

- **Every page a commit touches is turned into rows and built again from them, twice.** W5 keeps a changed leaf
  as bytes; the count to hold it to is pages turned into rows a commit, 48 for a step, and its floor is none.
- **A page is read 3.6 times in a commit.** The load, `left()`'s `parts`, and the reads between. W6 for
  `left()`; the count is `Store::page` calls a commit, 173 for a step, and its floor is the pages touched.
- **A length asked before every write.** `Handle::write` asks the file's length, an fstat, and so do `grow` and
  `cut`. The store knows the end it gave out. Floor: none.
- **A delete costs three and a half puts.** Not split yet.
- **A commit's pages lie in 23 runs.** One call a run is `cost.page-written-once`; how many runs is W3a's.
- **`reclaim_before` costs 130 to 170 µs a commit** in the durable and reply phases and under a microsecond in
  the first. Not split yet.
- **An append turns four leaves into rows** to change one cell and a catalog entry.

What is over LMDB's at the design's best, and the change that would close it (plan.md, Open questions):

- **More pages for the same keys, and fewer bytes.** A reply flush touches 120 of the door's 4 KiB pages
  (0.47 MiB) where it touches 81 of LMDB's 16 KiB (1.3 MiB); a step 46 (0.18 MiB) against 31 (0.5 MiB). What a
  page costs whatever its size, a `Store::page` call, a header, a sum begun, a place in the free space, is paid
  half again as often, and what it costs by the byte a third as much. E2 read what a larger page buys, and the
  page stays 4 KiB.
- **The acts of a write.** A get inside a write is a get of the read path with the write's own pages before it,
  and its floor is that row's, 1.3 µs against LMDB's 1.0 or so: R13 is what closes it, there and here.
- **A record and a page for every change.** The door writes a commit's pages and its record; LMDB writes its
  pages and a meta page. The record is what makes one sync enough, which is where the durable rows win. Nothing
  to change: the rows with nothing synced pay it, about 100 µs of a step.

### A step's commit on W6's head

The same counters on #368's head `36fbccb` (W6 over W5), the same trace, 2026-12-11, loaded (12 to 33 on 10 cores).
The counts are set beside master's. The times are this run's and are for their shares: the load was not the load
of master's run, so a time here is not set beside a time there.

| A commit of | Pages turned into rows | `Store::page` calls, and copies | `left()`: found as noted, read again | Put out, in calls | fstat |
| --- | --- | --- | --- | --- | --- |
| A step, master | 48 (28 leaves, 20 branches) | 173, 52 | 0, 46 | 47 in 23 | 27 |
| A step, W6 | **21.9** (1.3 leaves, 20.5 branches) | **128**, 52.7 | **46.2, 0** | 47.4 in 21.4 | 25.5 |
| A reply flush, master | 123 (73 leaves, 50 branches) | 410, 224 | 0, 120 | 125 in 31 | 35 |
| A reply flush, W6 | **51.9** (2.4 leaves, 49.5 branches) | **290**, 124.3 | **118.9, 0** | 124.2 in 32.9 | 37.0 |
| A flush with the text put whole, master | 2,370 | 7,060, 4,690 | 0, 2,340 | 2,400 in 610 | 610 |
| A flush with the text put whole, W6 | **1,106** (21.6 leaves, 1,084.7 branches) | **4,721**, 2,374 | **2,323.7, 0** | 2,388 in 599 | 604 |
| A flush by append, master | 4 leaves | 18, 2 | 0, 2 | 6.1 in 3.2 | 7 |
| A flush by append, W6 | **1** leaf | 16, 2 | **2, 0** | 6.4 in 3.4 | 7.4 |

W5 holds: 26.5 of a step's 27.9 leaves are taken as their page's bytes. W6 holds: no page is read again for
`left()`. A page is now copied out of the file once in a commit, 52.7 copies for a step and 124.3 for a flush,
where a flush copied 224.

**The step's tree commit, 899 µs of the write's 1,819, by part:**

| Part | A step, µs | A page of the commit, µs | A reply flush, µs | What it does, in counts |
| --- | --- | --- | --- | --- |
| The pass that writes | 409 | 8.6 | 1,285 | 47.4 pages laid out and summed; 20.5 branches built from entries |
| The counting build | 157 | 3.3 | 483 | Every node of the commit built once more, to count the pages it needs |
| The calls that write (`put_out`) | 119 | 2.5 | 278 | 22.4 pwrite of 198 KiB, an fstat before each |
| `left()` | 117 | 2.5 | 528 | 46.2 pages found from their notes, none read; 71 µs of it is `reached` and `pages_of` |
| The join | 32 | | 191 | 0.3 pages loaded for it |
| The chain's pages (`write_space`) | 17 | | 58 | |
| The runs taken | 16 | | 19 | 21.4 runs |
| Given, queued, walked | 7 | | 16 | |
| `reclaim_before` | 0.3 | | 107 | 84 in a durable step |
| Not under a timer | 24 | | 87 | |
| **The whole** | **899** | **19.0** | **3,053** | 24.6 µs a page of a flush |

A flush with the text put whole is the same shares at twenty times the pages: 64 ms of tree commit, the pass
that writes 28.0 of it, `left()` 11.7, the counting build 10.3, the calls that write 4.9, the join 3.7. A flush
by append is 128 µs under this load, 109 of it the tree's commit: the chain's pages 32, the calls that write 21,
`reclaim_before` 20, the pass that writes 15; a reply of 240 such flushes is 31.5 ms at the median.

Outside the tree's commit, a step's write appends its record in 105 µs and a flush's in 308. Inside the write
and before the commit, loaded, a get is 2.5 µs, a put 6.6 and a delete 11.6.

What the split says is left, largest first, each sent to the kernel's writer:

- **The pass that writes is 45% of a step's commit and 42% of a flush's**, 8.6 to 10.3 µs a page where a page
  laid out from bytes it already has and summed once is under a microsecond. Every changed branch is still
  turned into entries and written from them: 20.5 a step, 49.5 a flush. The count to hold it to is pages turned
  into rows a commit, 21.9 and 51.9, and its floor is none.
- **Every node is built twice**, once to count: 157 µs a step, 483 a flush. Its floor is once.
- **`left()` reads nothing and still takes 117 µs a step and 528 a flush**, 2.5 to 4.4 µs for a page it finds
  from a note. Two thirds is `reached` and `pages_of`. Its floor is a lookup a page.
- **`Store::page` is called 2.7 times for each page a step touches**, 128 for 47, with one copy each. Its floor
  is the pages touched.
- **An fstat before every write**, 25.5 a step. Its floor is none.
- **A delete costs 1.8 puts and 4.6 gets.**

### The reads timed with R11, R12, R8 and R9 together

The four read pieces merged in a copy never pushed, `speed-reads` beside LMDB, 200 rounds, 2026-12-11, the machine
at a load of 10 on 10 cores. No record is written: two rows do not hold.

| Row | Before | Predicted | Read | Of LMDB's |
| --- | --- | --- | --- | --- |
| A get inside one snapshot | 2.2 µs against 1.4 | about 1.3 | **2.1 µs against 1.4**; 2.0 against 1.3 where the value is copied out | 1.47; 1.54 |
| A get with a snapshot of its own | 3.6 µs against 2.4 | 2.0 (R12) | **2.1 µs against 2.4** | **0.89: it holds** |
| A count of 100,000 | 0.09 of LMDB's | less | **11.2 µs against 1.01 ms** | **0.01** |
| A scan of 100,000, each row copied out | 3.2 times LMDB's | 1.2 times | **8.64 ms against 5.26** | 1.64 |

**Why a get inside a snapshot missed.** The prediction priced the leaf's copy alone and took the rest of a get
for LMDB's. Sampled, a get of 1.87 µs is: the leaf copied out of the map 0.39 µs; the entries of two branches
read by the search 0.33; the page looked for among what is kept, four times, 0.17; keys compared 0.16; the page
kept and the one before it pushed out 0.10; the new page's bytes zeroed before the copy 0.07; the leaf's cells
read 0.09. Three changes were then tried on a copy, each timed against the head right after it, to learn which
of those are work and which are waits for memory the samples land on:

| Tried | A get | What it says |
| --- | --- | --- |
| The head | 1.69 µs | |
| The readers of a cell and of an entry inlined | 1.67 | Nothing: they wait for memory |
| A kept page found by its number's place in a table, and a page read into the bytes of the one it pushes out | 1.76 | Nothing: nor is the map of what is kept the cost, nor the allocation |
| Every leaf kept, so that none is copied and each is searched where it lies | **1.40** | **0.29 µs is the leaf's copy**, over what a search of the leaf where it lies costs |

So a get is bound by memory: the door brings a leaf's 64 lines in to copy them, and LMDB waits for the seven or
so lines its search of a leaf four times the size looks at, one after another. A leaf searched where it lies
would put the door's get at LMDB's, 1.40 µs against 1.35 to 1.4. That is R13's second form and not its first:
the first form, a page read into bytes the reader already has, is the second row of the table and buys no time,
so it is not built for time. It stays the count it is (a get asks the allocator for its value alone).

**Why a scan missed.** The prediction took a walk in place for LMDB's cursor step once no rows were built. It is
not: a row of a walk in place costs 34 ns against the cursor's 10 (LMDB's count is 100,000 steps in 1.01 ms), and
both then pay the same 45 ns or so for a row's two allocations and copies. Sampled, a row's 34 ns is the walk's
own loop 42%, the cell read and held to its limits again 27%, the key built again from the leaf's prefix and the
cell's part 18% (two copies a row, the prefix's 24 bytes among them), and what is paid a leaf, its copy, its
bytes zeroed and its place among what is kept, 5%: 0.5 µs a leaf of 243 rows. With no leaf copied at all a row
is 33 ns, so a scan is bound by the work a row, not by memory. **R14** is that work, built on
`kernel/a-row-of-a-walk`: the prefix written once a leaf, and the reader of a cell inlined into the walk, since
what a row paid was its cell written to memory by the call and read back, and not the checks, which stay. Read
with it: a row by closure **16.5 ns** where 17 was written, and the scan copied out **6.95 ms against 5.00,
1.39 of LMDB's**, where 7.0 ms was written. What is left: by closure 16.5 ns against the cursor's 9.8; copied
out 69.5 against 50.0, of which the walk is 6.8 and some 12 ns a row is not yet accounted for.

**R13, the leaf read by parts, built and read.** On `kernel/a-leaf-searched-by-parts`, over R14: a get by a
reader that holds its commit, of a leaf it has held whole and no longer keeps, copies the leaf's first 256 bytes,
64 at each cell its search looks at and the cell found. The six read pieces merged in a copy never pushed, load 9
to 12:

| Row | Before | Predicted | Read | Of LMDB's |
| --- | --- | --- | --- | --- |
| Bytes copied out of the file by a get | 4,096 | under 700 | **396** where a leaf has some thirty rows; 1,235 where it has three hundred | LMDB copies none |
| A get inside one snapshot, R13 off and on in one sitting | 1.36 µs at the least of rounds, 1.59 at the mean | 1.50 at the mean | **1.07 at the least, 1.29 at the mean** | |
| A get inside one snapshot, beside LMDB | 1.9 µs against 1.3 | | **1.5 µs against 1.3** | 1.13, from 1.45 |
| A get with a snapshot of its own | 2.0 µs against 2.3 | | **1.7 µs against 2.3** | **0.72: it holds** |
| A scan of 100,000, each row copied out | 6.95 ms against 5.00 | no change | 6.54 ms against 5.22 | 1.25 |
| A count of 100,000 | 10.6 µs against 975 µs | no change | 11.7 µs against 977 µs | 0.01 |

The time did better than was written: the whole of the 0.29 µs the leaf's copy cost came off, where a third of it
was expected to stay as the cost of seven copies over one. The copies of parts do not show in the time. A get is
still 0.2 µs over LMDB's: it goes through the catalog's leaf and three levels where LMDB's goes through three
pages, and copies a leaf's parts where LMDB compares in the map. It is to be split by samples before anything is
changed for it. The scan's ratio moved with LMDB's own time and the load, not with R13, which changes no walk.

**R15, R16 and R17, built and read.** Each on a branch of its own over the one before, their records under the
read path. The reads beside LMDB are 200 rounds with every read piece merged in a copy never pushed, load 6 to
12; a row is from the door and LMDB timed in one program in turns, at the least of rounds.

| Piece | Row | Before | Predicted | Read | Of LMDB's |
| --- | --- | --- | --- | --- | --- |
| R15, a branch's entry read where its search is | A get inside one snapshot | 1.5 µs against 1.3 | 1.35 µs | **1.3 µs against 1.3** | **0.99** |
| R16, a walk's leaf in the reader's bytes | Pages asked of the allocator by a walk of some 400 leaves | one a leaf | one a walk | **1** | LMDB asks for none |
| R16 | A row of a scan by closure | 14.2 ns | 10.7 ns | **10.8 ns** | the cursor's step is 8.6 |
| R16 | A scan of 100,000, each row copied out | 6.50 ms against 5.20 | 5.7 ms | 6.16 ms against 5.22: **missed** | 1.18 |
| R17, a cell that lies whole read as two parts | A row of a scan by closure | 10.8 ns | 6.7 ns | **6.7 ns** | the cursor's step is 8.8 |
| R17 | A scan of 100,000, each row copied out | 6.16 ms against 5.22 | 5.2 ms against 5.2 | **5.07 ms against 5.31**, and 6.90 against 7.03 in a louder run | **0.95**, and 0.98 |
| R17 | A get inside one snapshot | 1.4 µs against 1.4 | no change | 1.4 µs against 1.4, and 2.0 against 1.9 in the louder run | 1.00, and 1.06 |

**Why R16's scan missed.** Its row by closure is as written. The scan copied out was written from the door
timed alone and set beside LMDB's time from the measuring program, where the two take turns and each reads some
5 ns a row more than alone. R16's record then laid 3.3 ns a row of what was left to a key copied right after its
end is written, from the copies timed alone. That was not what the scan paid over LMDB's: R17's walk still
writes each key's end before the copy, and the copies of a row cost the door 38.1 ns and LMDB 38.6. What it paid
was in the walk: the cell `Leaf::cell` answers, two parts and where each goes on, a hundred bytes, put together
on the stack every row and read back with loads wider than the writes that made it. Sampled while the scan
copies rows out, that place was 14 ns a row. R17 reads a row that lies whole as its key's part and its value and
puts no cell together.

**E4, keys asked for together in one descent, built and read.** On `kernel/keys-in-one-descent`, over R17:
`snap.get_many_with(tree, keys, |nth, value| ..)` answers keys given in order by going down the tree once. A
row LMDB has no like of but as many gets, which is what it is read beside; a cursor set to each key in turn has
not been timed. A tree of a million rows, load 15 to 40, each of the three given keys of its own every round,
the least of rounds and the median, a key:

| Row | Before, as many gets | Predicted | Read | Of a get | Of LMDB's gets |
| --- | --- | --- | --- | --- | --- |
| Pages gone into, the keys of one leaf | 3 a key | 3 for them all | **3** | | LMDB searches 3 a key |
| Cells looked at, the 37 keys of one leaf of the test's tree | 165 | 1 a key | **1 a key**, and two more for the leaf's one long key | | |
| Cells looked at, keys not there between them | as many as a search | 1 a key | 2 or 3 a key: **missed** | | |
| 450 keys spread over the tree | 918 ns, 1,010 at the median | 0.8 of a get | **740 ns**, 845 | **0.81** | 0.69 |
| 150 keys one after another, each searched for in its leaf | 452 ns, 500 | under 0.2 of a get | 126 ns, 150: **missed** | 0.28 | 0.43 |
| 150 keys one after another, each looked for from where the last was | 126 ns | 45 ns | **23 ns**, 40 | **0.05** | 0.08 |

**Why the neighbours missed first.** A key under a page with others was searched for in its leaf from the
leaf's first cell, eight looks of 243 and each a cell read and held to its limits; a get of it does the same
looks, so going down once took away the two pages above and no more. Looked for from where the last key was, a
key that is the next cell costs one look. **Why keys that are not there missed:** the cell such a key would have
been at is before the key after it, which goes one cell on, so the look at it is followed by one two on and one
between.

### The write rows on master with W5 and W6, read on a runner

The measuring program's step and reply rows do not end on a desk under other work: 57 minutes without ending,
its two databases at 2.5 GiB. They were read on a hosted runner instead (2026-12-11, the `readings` workflow,
run 48781440127, master `f5e47ff`, macOS on 3 cores, started loaded). The run ends red, since
`speed.step-and-reply` does not hold. At the median, the door against LMDB:

| Row | The door | LMDB | Of LMDB's | Before W5 and W6, on a desk |
| --- | --- | --- | --- | --- |
| A step, nothing synced | 7.35 ms | 3.06 ms | **2.40** | 2.78 |
| A step, durable | 4.82 ms | 6.50 ms | 0.74 | 0.82 |
| A reply as the app writes it, nothing synced | 3.28 s | 398 ms | **8.2** | 10.2 |
| The same, durable at every flush | 3.81 s | 5.48 s | 0.70 | |
| A reply with the text put whole, nothing synced | 54.3 s | 5.01 s | **10.8** | 10.3 |
| The same, durable | 62.3 s | 78.3 s | 0.80 | |

Another machine than the figures before, so it is the ratios that are read beside each other. W5 and W6 moved
the step and the reply as written a little, and the text put whole not at all. What that row pays is counted
under the write path: a put of the 18,800-byte text asks the allocator some 500 times for some 350,000 bytes and
copies the value whole six times (W13, #389).

### The write rows on master with W20, read on a runner, and the syncs in them

Read 2026-12-12 on hosted runners, macOS on 3 cores, started loaded: master `9cf8589`, W9 to W20 merged (run
48932678232), and the same commit with the door's syncs of a file counted and timed for each row (run
48934294031, branch `scratch/sync-shares`, never to merge). Two machines, so two sets of ratios:

| Row | Of LMDB's, the first | The second | At W15's head (run 48877779025) |
| --- | --- | --- | --- |
| A step, nothing synced | **1.98** | **1.85** | 2.20 |
| A step, durable | 0.37 | 0.62 | 0.65 |
| A reply as the app writes it, nothing synced | **10.86** | **8.30** | 8.1 |
| The same, durable at every flush | 0.55 | 0.65 | 0.86 |
| A reply appended to, nothing synced | **7.39** | **6.55** | 7.4 |
| The same, durable | 0.63 | 0.58 | 0.77 |

The three made durable hold on both. The three with nothing synced do not, and the two replies did not move
with W17 to W20, which took a quarter of a flush's time on a desk. **Why: on the runner they are syncs.** What
the second run printed, each row whole with its settling rounds:

| Row, nothing synced | The door's time | Its syncs of a file | In them | Share | Without them, of LMDB's |
| --- | --- | --- | --- | --- | --- |
| A step | 0.65 s | 1 | 6.8 ms | none | 1.85 |
| A reply as the app writes it | 13.2 s | 59 | 8.8 s | **66%** | about 2.8 |
| A reply appended to | 132 s | 624 | 62.7 s | **47%** | about 3.4 |

The door's time is its median by the row's rounds, six replies and 220 steps with the settling ones, so the
shares are to a tenth. A sync
on the runner is 100 to 150 ms, where a desk's is 4 to 20. The reply appended to syncs 0.43 times a flush,
624 in 1,440. **What each sync was for was not printed**, so the split is a desk's rates at a tenth of the
shape carried over, and they do not add to what was counted: a segment of 1 MiB made every 4.9 flushes and
synced twice is 0.41 a flush, some 590 of the 624, and a checkpoint once in some 35 flushes, itself an
estimate, with three syncs is 0.08, some 125. Together 0.49 against 0.43 counted, so one of the two rates is
lower at the whole shape, and which is not known. What stands either way: most of the syncs are a segment's
by the desk's count of segments, which the shape does not change, since a flush journals the same bytes at
any shape; so **at the whole shape it is the segment made (W22) that the rows pay first, and the
checkpoint's bound (W16) is at most a fifth of the syncs**, the other way about from a tenth of the shape on
a desk, where a checkpoint is due every 3.9 flushes. W22 (#413) makes 5 segments where 97 were made.
**Written before its reading** (run 48940893046, `scratch/sync-shares-w22`, #413's head with the counting, the data file's syncs counted apart: each is a checkpoint):
the reply appended to with nothing synced about 3.7 of LMDB's on a runner and the reply as the app writes
one about 3.2, the syncs counted under 80 and under 15. **Written again before the reading was in, on the
reviewer's finding** that checkpoints alone at one in 35 flushes are some 125 syncs: the first figure took
every sync but a few for a segment's. If the checkpoint's rate is the desk's estimate the reply appended to
keeps some 125 syncs of checkpoints and some 36 of 18 segments of 16 MiB, about 160, and reads about 4.2 of
LMDB's; if the 0.43 counted is right and the segments are 0.41 of it, checkpoints are some 30 syncs and it
reads about 3.7 with under 80. The reading says which: under 80 syncs or about 160. Both stand as written.

**Read (2026-12-12, run 48940893046, `0e6fb05`: #413's head, now master's code, with the counting). Both
predictions missed, and the conclusion above is taken back: it is the checkpoint.**

| Row, nothing synced | Of LMDB's | The door's time | Its syncs | Of the data file | In them | Share | Without them |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A step | 2.44 | 0.63 s | 0 | 0 | 0 | none | 2.44 |
| A reply as the app writes it | **10.29** | 12.6 s | 16, from 59 | 4 | 9.2 s | **73%** | about 2.8 |
| A reply appended to | **6.52** | 127 s | 268, from 624 | 82 | 67.6 s | **53%** | about 3.1 |

Made durable the three are 0.41, 0.61 and 0.75. W22 took the syncs written: 356 fewer in the reply appended
to, 43 fewer in the other. **It took no time**: the syncs' time is 67.6 s where it was 62.7, and the row reads
6.52 where 3.7 or 4.2 was written. **Why both missed:** each prediction priced a sync at the row's mean, 100
ms, and a sync is not one price. A segment's sync is of a megabyte just written. A checkpoint's sync of the
data file is of everything the row wrote since the one before: 82 checkpoints in 1,440 flushes, one in 17.5
and not one in 35, each some 0.8 s; and 4 in the reply as the app writes it, each some 2.3 s. So the time was
the data file's sync before W22 and after it, the 378 syncs of segments W22 took were cheap ones, and what
was written above, that the rows pay the segment first and the checkpoint's bound at most a fifth, was the
count's share and not the time's.

**What that sync is.** It is the row's bytes going to the disk: a quarter of the file, 330 MiB, between two
checkpoints of the reply appended to, at some 400 MiB a second on this runner. LMDB with nothing synced
writes the same pages into the system's cache and returns; the system writes them out after the clock has
stopped, or never before the reading ends. The door cannot give a page out again until the checkpoint that
frees it is durable, so it pays for the disk inside the row, and it pays on the thread that commits:
`Db::committed_by_this_thread` takes the checkpoint in the write that passed the bound (design.md,
Backpressure). **So the time is the data file's sync, paid in the writer's call.** Whether a larger bound
cuts it or only moves it is not read on a runner. If a sync is by the byte it only moves it; but a desk says
it cuts: the bound ten times larger took the reply appended to from 32.4 to 23.56 ms a flush at a tenth of
the shape (W16, below), most of the checkpoints' time gone and not moved, which is what is read if the
system writes pages back by itself between two checkpoints and a sync after a longer wait finds less left.
**So W16 has two pieces to choose between, the bound and who waits, and a reading says which** (the
reviewer's finding, on a conclusion that went past the reading). The first is read by the same scratch bound
on a runner: run 48947368865, `scratch/sync-shares-bound10`, never to merge. Written before it, and not
known: if the syncs' time in the reply appended to falls with the checkpoints, to under 20 s where it is
67.6, the bound cuts it; if it stays over 50 s in fewer and longer syncs, it only moves it. The second, a
checkpoint asked for at the bound and taken off the writer's path with the writer made to wait only at a
second bound, would take the syncs out of these two rows, which read about 2.8 and 3.1 of LMDB's without
them; what it does to the rows made durable, whose journal syncs would share the disk with it, nothing has
read. It is a piece of the design, with a model first, and not the measurer's to begin.

**Read (2026-12-12, run 48947368865, `scratch/sync-shares-bound10`: the same code with the bound ten times
larger). The syncs' time in the reply appended to is 1.1 s where it was 67.6, under the 20 s written, and it
does not say the bound cuts it: the reviewer's finding, which stands. The scratch's bound is ten quarters of
the file, and the pages that wait are pages of the file, so they never reach it: any bound over the file's
length is one the pages cannot meet. What was read is the rows with the page bound switched off, and the test
written could not tell a cost cut from a checkpoint that never falls in the row.**

| Row | Of LMDB's, the bound as it is (48940893046) | The bound ten times larger | The door's syncs in the row | Of the data file |
| --- | --- | --- | --- | --- |
| A step, nothing synced | 2.44 | **1.03** | 0 | 0 |
| A step, durable | 0.41 | 0.37 | 220 in 0.24 s | 0 |
| A reply as the app writes it, nothing synced | 10.29 | **3.42** | 2 in 0.07 s, from 16 in 9.2 s | 0, from 4 |
| The same, durable at every flush | 0.61 | **0.20** | 1,444 in 1.2 s, from 1,452 in 11.0 s | 0, from 5 |
| A reply appended to, nothing synced | 6.52 | **3.66** | 19 in 1.1 s, from 268 in 67.6 s | 1, from 82 |
| The same, durable | 0.75 | **0.30** | 1,474 in 6.6 s, from 1,632 in 188.8 s | 0, from 82 |

Two machines, so a ratio is read beside a ratio. The three with nothing synced still do not hold; the step is
level. **What was not written and was read: the rows made durable are faster by as much.** A flush made durable
syncs the journal 1,450 times either way, and those syncs took 11.0 s and 188.8 s with the checkpoints among
them and 1.2 s and 6.6 s without: a journal's sync after a data file's sync, on this runner, waits for what
the data file left. So the checkpoint's sync of the data file was in all six rows, and in the load: 453 syncs
in 73 s to load the file, and 294 in 2.7 s.

**What this reading does not say, and has to be read before a bound is chosen.** One checkpoint fell in the
whole run, where ten times fewer than before would be some 8 in the reply appended to: what fired was not the
page bound, and the pages that waited were not given out again. What that costs is the file: its length after the
replies was not printed (after the load and the steps it is 1.03 GB, and 1.34 GB with the bound as it is,
shorter and not longer, for a reason not looked for). A bound that is never reached in a row is a checkpoint
never paid in it, as LMDB with nothing synced never pays one; it is paid after, or in the file's length. So
this says the time is the checkpoints' and that fewer of them cut it. It does not say what bound is right,
nor that the door is at 3.4 to 3.7 of LMDB's in a run long enough to meet its bound: the profile's run of 75
seconds a row, with the bound as it is, read the step at 8.9. **The reading owed, started 2026-12-12** (runs
48953495360 and 48953504164, `scratch/bound-2` and `scratch/bound-3`): the bound at half and at three quarters
of the file, which the pages can meet, the data file's length read after each row, and the checkpoint the row
put off taken and timed after it. Written before either is read, for the reply appended to with nothing
synced: at half the file 35 to 45 syncs of the data file and 40 to 65 s in the syncs with the checkpoint after,
the cost being by what is dirty and so mostly moved; under 34 s says a sync's cost is its own and the bound
cuts it by the count. At three quarters 24 to 30 syncs and 35 to 65 s. W16 is the kernel's writer's, with both pieces still before it.

**The step is not syncs:** 1.85 to 1.98 of LMDB's with one sync in the row. Sampled on a desk at a tenth of
the shape it is a third checkpoints, which the whole shape does not pay; what is left there is `pwrite` 7.5%,
moves 5%, a page's sum 4%, Blake3 2.5%, and a tail.

**The step's budget below is not a floor.** It put the step after W1 to W6 at 1.1 to 1.5 of LMDB's and the
runner read 2.40 then, so what it adds up is about half of what a step costs, and its "about level" is held
by nothing. The 2.4 written for the reply appended to is one figure's, at a tenth of the shape, with a
checkpoint's syncs in what it was measured beside. Neither is a floor for a row at the whole shape. What can
be said: with the syncs out, the two replies stand at 2.8 and 3.4 of LMDB's on a runner and the step at 1.9,
and each needs its own sample at the whole shape before a floor is written for it.

### Which rows are where

- **At the floor, with a count test holding it:** none yet on master. #369 brings a get to its leaf alone, and
  R12 a begin to nothing copied and nothing allocated, each with its counts asserted.
- **Under LMDB's time already, and over the design's best in counts:** a durable step (0.82), a durable commit
  alone (0.51) and from four processes (0.20), a count (0.09), a reply by append (0.18 of LMDB's flush).
- **Under LMDB's with the read pieces not yet merged:** a get with a snapshot of its own (0.64, from 1.47), a
  count (0.01, R8), a scan (0.95 with R17, from 3.2): each with its counts at the design's best and asserted.
- **A row LMDB has no like of, under as many of its gets:** keys asked for together (E4), 0.69 of LMDB's gets for
  keys spread over a tree and 0.08 for keys one after another, its pages gone into and its cells looked at
  asserted. Not merged.
- **At LMDB's with the read pieces not yet merged, and no margin:** a get inside a snapshot, 0.99, 0.98, 1.00
  and 1.06 in four runs, from 1.58. Its count is at the design's best with R13, 396 bytes of its leaf copied
  where the leaf is not kept. `speed.reads-no-slower` holds or does not by the run on this row alone.
- **Over LMDB's time, by counts the design can bring down:** the text put whole (10.8 on master with W5 and W6,
  on a runner), a reply flush as the app writes it (8.2), a step with nothing synced (2.40). The three keep
  `speed.step-and-reply` from holding.
- **Over LMDB's at the design's best**, each with its change above: a reply flush as the app writes it and with
  the text put whole, by the acts and the record.

### The read rows on master with the read pieces merged, read on a runner

2026-12-11. `speed.reads-no-slower` holds and its record is taken (#396): the `readings` workflow on a hosted
runner at master `e33edcf`, which has R7 to R17, load 0.58 on 3 cores (run 48827772442). Two more runs of it
stand beside: master before R9 to R17 (`4562723`, run 48825788202) and the chain with E4 and R18 (`c3f1efe`,
run 48825801774). Each is the door against LMDB at the median, in one program in turns.

| Row | Before R9 to R17 | Master, R7 to R17 | With E4 and R18 |
| --- | --- | --- | --- |
| A point read inside one snapshot | 2.1 µs against 1.4 (1.5): does not hold | 1.6 µs against 1.8 (0.89) | 1.3 µs against 1.4 (0.93) |
| A point read with a snapshot of its own | 2.1 µs against 2.5 (0.84) | 1.7 µs against 3.1 (0.56) | 1.4 µs against 2.5 (0.56) |
| A count over 100,000 keys | 8.2 µs against 1.05 ms (0.01) | 17.5 µs against 1.15 ms (0.02) | 11.6 µs against 1.03 ms (0.01) |
| A scan of 100,000 rows | 7.50 ms against 4.23 (1.77): does not hold | 4.37 ms against 4.66 (0.94) | 3.92 ms against 4.21 (0.93) |

Each run is on a virtual machine of its own, so a column's ratios are read and its times are not set against
another column's. R18's margin is not read from these: 0.93 with it against 0.89 without is inside what a runner
moves. On the desk, loaded (8 to 14 on 10 cores), the program at master `dbb4ac6` and at #392's head in turns,
four rounds each: a point read inside a snapshot is under LMDB's in three rounds of four with R18 and two of
four without, at the tenth of a microsecond the program prints, which is too coarse to put a figure on it;
R18's own timing stays its evidence. Every other row holds in all eight.

### The order from here

Largest time over LMDB's first. The write path's are findings for the kernel's writer, timed again on each head
it pushes; the read path's are the measurer's to write.

1. A reply flush as the app writes it, 5.6 ms over: W5, W6, the length asked before every write, the delete.
2. The text put whole, the same pieces, and its value copied once where it is copied six times (W13). The
   app's own way out is the append, which is under LMDB's now.
3. A step with nothing synced, 1.06 ms over: the same pieces, and the runs a commit's pages lie in.
4. A get inside a snapshot, under LMDB's by a tenth: what it pays that LMDB does not is finding its three
   kept pages, a sixth of it by R15's sample, and the leaf's parts copied. R18 finds them in a table, 5% of
   a get at the least of rounds (#392).
5. The read pieces merged: R7, R11, R12, R8, R9 with E3, R14, R13, R15, R16, R17 and E4 are, and R18 is open
   (#392). Every read row is at its floor on master.
6. A scan and a get with a snapshot of its own: under LMDB's. Nothing to build.
7. A `ReadOnly` read: where a commit follows the load it copies the last record and eight bytes of the journal,
   198 bytes in three copies, each of which asks the segment's length (W12, #389); D2c takes the record away.
8. The durable rows, which are under LMDB's: a sync carries 2.5 commits of four where it could carry four.

## The order

1. Land what is open on what the pieces stand on: the chain of space pages (#253, with its golden page #254),
   the sum by the system (#256), the sizes held in the step's reading (#255).
2. The write path: W1, W2, W3.
3. R1, whose design is reviewed and whose model is next. It touches no file W4 to W6 touch, so it may go beside
   them.
4. W4 (its model first), W5 (its design note first), W6. W7 goes beside any of them once W1 is in, and so does
   W3b once W3 is. W3a is a reading at W3's head. W8 goes where the kernel's writer waits.
5. The read path: R3 to R9, then R10 if a reading asks for it.
6. C1 and C2, the checkpoint.
7. [After the speed work](#after-the-speed-work).

What elmdb has asked for is [What elmdb asks](#what-elmdb-asks): each of its requests open on this repository is
closed, landed or refused with why, before hardwood is called landed, and none of them holds W1 to W3. elmdb's
cutover to hardwood is elmdb's, in its repository, and is not waited for here (the owner, 2026-12-09).

D2c, the idle writer's vouching record, goes after W6 (the kernel's writer, its model first).

D1, the wait that gives up, touches nothing W1 to W6 touch. It goes where the kernel's writer is waiting on a
review or a run, and no later than after W6.

After each of W1 to W6 and R1 to R9 the measurer reads the step and the reads again, and the runner's reading is
dispatched. The order is by what each returns, largest first, except where one piece makes the next one smaller.

## The write path

A step of ten handlers with nothing synced is about 3.9 ms on the door and 0.25 to 0.34 ms on LMDB. It asks 55
gets, 43 puts in 40 units, and its commit changes about 39 pages: 25 leaves and 14 branches. Where the 3.9 ms
goes:

| Part | µs a step | Piece |
| --- | --- | --- |
| The commit: what it says of the space | 1,300 | W1 |
| The commit: the space copied to put back if refused, and dropped | 220 | W1 |
| The commit: its pages built to be counted | 640 | W2 |
| The commit: its pages built to be written | 780 | W3 |
| The commit: what it stops using, found by walking the commit before | 100 | W6 |
| The commit: the record and publishing | 70 | W6 |
| The commit: the write's rows dropped | 190 | W5 |
| Begin | 93 | W4 |
| 43 puts, of which pages turned into rows 160 | 300 | W5 |
| 55 gets | 225 | R1, R3, R7 |
| 40 units | 90 | Holds: LMDB's child transactions cost it more |

A commit of one new row is 1.5 to 1.6 ms on that file and 0.11 ms on an empty one: the charge is fixed for each
commit and grows with the file. LMDB's is 24 to 35 µs.

### W1. What a commit says of the space, from what changed

*Bookkeeping.* Writer: the kernel's. Branch `kernel/space-recorded`, on #253. Built there, with one count owed;
not yet a pull request.

**What is wrong.** Every commit reads the whole of the free space four times and sorts part of it. In
`tree/chain.rs`, `Db::now()` collects and sorts every extent that waits (`space.queued()`), copies the whole
`Space` in `free_and_out()`, and copies what was dropped; `write_space_after` calls it twice, since taking the
chain's own pages changes what is free; `Diff::between` then walks both whole lists. In `tree.rs`, `commit_of`
copies the whole `Space` so that a refused commit can put it back. `Hold::wants_checkpoint` sums every extent
that waits after each commit. On a file with 10,700 free extents and 14,400 waiting, that is 1.5 ms of each
commit, whatever the commit changed.

**What to do.**

1. `Space` records each change as it is made, since the last commit: an extent given, taken, queued, released.
   The record is what `Diff` holds now: what went out of free and what came in, and the same for what waits. As
   built, `Space` keeps `told`, what a commit says is free: what is free and what is held out, joined. What was
   dropped is a short list and is still compared, which costs what was dropped and no more.
2. `write_space_after` writes the chain's page from that record. Taking the chain's own pages adds to the record,
   and the loop runs until the record fits the pages taken, as now.
3. `commit_of` keeps an undo list in place of `space.clone()`: each change, undone in reverse if the commit is
   refused.
4. `Space` keeps a total of the pages that wait, raised by `queue` and lowered by `release`, and `tree::Db::waiting`
   answers from it. Where the oldest reader bounds what counts, keep a total for each commit that queued, in the
   map that is there already.
5. Begin the chain again (`again`) from the record of everything, which is the one place the whole is read.

**Before code.** Nothing is modelled: the chain's pages hold the same bytes. `Diff::between` stays, as the
definition.

**What closes it.**

- The equality, as step 3 has it: an assert in the kernel, where debug assertions are, that at every commit the
  recorded changes equal `Diff::between(before, after)` and the kept total equals the sum; and
  `crates/kernel/tests/changed.rs`, drawn from a seed, which asserts it reached a commit refused at its last
  step (the undo list leaves the space and the record as they were), a mark rolled back, a tree dropped and the
  chain begun again. A checkpoint that releases and a recovery, after which the record is empty and the totals
  are those of what was read, are reached by the simulations that drive the assert.
- A test of `Space` against a model, drawn at random, that holding out and holding out again never change what
  a commit says is free.
- `cost.run-by-what-it-changed`, in part: the same commit in a file with 100 free extents and in one with
  10,000 looks at the same number of extents. The kernel counts the extents it looks at: that count is owed,
  and is added once the claim is on master.
- #254's golden page still passes: the bytes did not change.

**How it is measured.** The step falls by about 1.5 ms, and a commit of one row to about 0.25 ms.

**Traps.** `hold_out` and `hold_out_again` move extents between what is free and what is held out and never
change the two joined, so they record nothing. `claim` does change the two joined, by the part of the extent that
was held out, and records that. A replay releases what waited in its checkpoint, through `release`, which
records; a recovery ends in `adopt_space`, which leaves the record empty. The record is of what the commit says,
which counts what is leased as free (`Db::now`'s comment).

### W2. A commit's pages counted without being built

*Bookkeeping.* Writer: the kernel's. After W1. Being built on `kernel/space-recorded`.

**What is wrong.** `commit_claimed` calls `build` twice: once with `Plan { counting: true }` to learn how many
pages the commit needs, so that `runs` can take them from the smallest free extent that holds them all
(`space.commit-in-runs`), and once to write. The counting pass does everything the writing pass does but the
write: it cuts every changed leaf and branch, lays each page out, seals it and sums it again. It is 640 µs of a
step, and plan.md owes it as "A commit is packed twice".

**What to do.** Count from the cuts alone. The counting pass does the cuts, the spills and the placing, and
hands the level above a child that stands in for each page it would write; laying out, lifting, summarising,
sealing and summing are done once, in the pass that writes.

Keeping the pages the counting pass laid out, to write them in the second, does not hold for every leaf, and is
not what is built. A cell that names a spill holds the spill's page number, and that number is given in the pass
that writes: a value over a quarter of a page, the rest of a long key, the head of a value that grew. So such a
leaf's bytes as counted are not its bytes as written.

**Before code.** Nothing is modelled. As step 3 has it: the old counting pass, whole, is kept where debug
assertions are, and the counts the new code reaches (`singles` and `values`) are held equal to its at every
commit.

**What closes it.** `cost.page-written-once`, in part: the kernel's count of pages summed and of pages laid out at
a commit is the number it wrote, where today it is twice that. A write that spilled is counted from its last
spill: a page the spill wrote and the write then changed is written once more at the commit.
`space.commit-in-runs` still holds.

**How it is measured.** The step falls by about 0.35 ms: laying out, lifting, sealing and summing leave the
counting pass. The search for the cut and the branches' share of it, about 0.25 ms, stay in both passes until
W3 makes the search one pass.

**Traps.** A value that spills (`Value::Here` longer than a cell holds, `Value::Grown`) takes pages in the pass
that writes it: the count of those (`values`) is separate from the count of single pages (`singles`) and must stay
right. The child that stands in for a counted page must say it holds a row, a count of one: a catalog entry with
a root and a count of none is refused (`catalog::Entry::is_one`).

### W3. The pass that writes

*Bookkeeping.* Writer: the kernel's; the simulated system's part is the reviewer's. After W2.

**What is wrong.** In `write_leaves` and `write_branches` (`tree.rs`):

- The search for where to cut is quadratic. `fit(from, to + 1)` sums the size of every row from `from` again each
  time `to` moves on: about a thousand calls of `sizes` for a leaf of 44 rows. 140 µs a step.
- Every row of every leaf written is hashed again (`value.lift(key)`), changed or not: about 1,090 rows a step
  for 43 changed. design.md has the content hash kept incrementally. 200 µs a step with building the cells.
- Each page is summed twice: `writer.finish()` seals it and its sum is dropped, then `page::checksum(&page)` sums
  it again. 61 µs a step.
- Each page goes to the system in a call of its own, though `runs` took them one after another. 98 µs a step,
  where runs in one call each are about half.

**What to do.**

1. The cut, in one pass: keep the sum of the sizes as `to` moves. When the shared prefix shortens by `d` bytes,
   each of the `n` rows counted so far grows by `d`: add `n * d`. A key that goes on elsewhere does not grow;
   handle it apart. `evened` is given the same sums.
2. The hash: a leaf's hash is a wrapping sum of its rows' lifts, and its parent's entry has it. Carry each node's
   hash with it in memory; on a put, a delete or a put over, add the new row's lift and take away the old row's,
   which the write has since it read the leaf. A leaf that is cut sums the lifts of the smaller part and takes
   them from the whole for the other.
3. One sum: take what `writer.finish()` returns. Once #256 is in, the sum is `File::crc32c`'s, as a read's is.
4. A run in one call: the pages of a run are laid out in one buffer, one after another, and the buffer is
   written by one `File::write`. `File` gains nothing, every system is asked the same, and a page costs no
   buffer of its own. A write of several buffers at one place (`pwritev`) is not the way: Windows' gathered
   write asks for unbuffered, page-aligned I/O, so there it would stay a call a page and the claim would hold on
   two systems of three. A commit places its pages as it builds them, a leaf, then its parent once its children
   are placed, then the catalog, so a run fills in the order of the build and not of the file: its buffer goes
   out once the run is full, or when the build ends. Keeping every run's buffer until the build ends is the
   simple way, and holds no more than the write's bound on what it keeps in memory lets a commit hold. The pass
   that spills builds the same way and is written the same way.

**Before code.** Nothing is modelled. Three equality checks on a seeded run: the cuts equal the old search's; each
node's carried hash equals the sum over its rows; the bytes written are the bytes the old pass wrote.

**What closes it.** `cost.page-written-once`: one sum a page, one call a run, counted by the simulated system.
`cost.run-by-what-it-changed`, in part: rows hashed at a commit are no more than rows changed plus the rows of
one part of each leaf cut.

**How it is measured.** The step falls by about 0.9 ms, the cut in the counting pass with it. After W1 to W3 it
is about 1.1 ms.

**Traps.** The content hash of the database is also in every record and is compared at replay: an error in the
carried hash is found there, which is late. The equality check is what finds it early. The carried hash moves
with the rows wherever rows move between nodes, and a put and a delete are the least of it: a leaf joined to its
neighbour takes the lifts of the neighbour's rows, and settling moves them again (`Db::join`, `refence`). Those
are where a carried hash goes wrong, and the seeded run must reach each. A run is now what a write to the file
is: a write the system refuses refuses the whole run, and a crash tears a run anywhere, between any two of its
pages and within any one. The crash simulation tears there, and the journal's model is read for whether "a page
written or not" is anywhere taken for granted of pages a commit writes. `Summary` (`summary_of`)
is recomputed beside the hash and is not additive for every built-in summary: leave it as it is unless a count
shows it matters.

### W3a. Where a commit's pages lie

Writer: none yet. It is a reading first, the measurer's, at W3's head, and then a decision.

**What was found** (2026-12-09, W3's `runs.rs`; each figure was written down first, and each was wrong).

| A database of 100 thousand rows, then 1,000 steps of five scattered puts | Pages a commit | Runs | Expected |
| --- | --- | --- | --- |
| Every seventh row deleted first, and a thousand such steps before | 11.8 | 3.3: none in one, nine in ten in 4 or fewer | nine in ten in at most 2 |
| Nothing deleted | 15.1 | 14.2: none in one, nine in ten in 16 or fewer | nine in ten in 1 |

A commit's pages are taken from what is free, the largest extents first, and from the file's end only once
nothing is free (`runs_apart`). What a step frees is the old copies of the pages it wrote again, each written
at another time and so lying apart: it takes single pages and frees single pages, and a run never forms. The
file does not grow. The database with rows deleted does better only because its deletes freed extents of
several pages, and it is on its way to the other as steps use them up. So the steady state of small commits
is close to a call a page, and W3's call a run saves little there: what W3 returns is the cut, the hash and
the one sum, which are most of what it was written for.

Those are the tree's pages. A commit's pages of the space chain, one or a few, are written by a call of their
own (`write_space_after`): [W3b](#w3b-the-chains-pages-in-the-last-runs-call).

**Why it is so, and what would not be.** A page's place is given back when the page is written again, and
pages written together are not written again together: a root lives one commit, a branch above the leaves a
few commits (five of some thirty-five are written again by each step here), a leaf some hundreds. So a run
written by one commit comes free a page at a time over hundreds of commits, and any policy that only chooses
among free pages finds single ones. This is the same for LMDB, which takes a commit's pages from its free
list and writes each stretch of pages one after another in a call, without a map to write through as
`crates/measure` opens it.

**What it does to the budget.** [The step's budget](#the-steps-budget) has 39 pages written at 41 µs, a call a
run, and took a run to be most of a commit. In the steady state it is near a call a page: about 37 calls and
the chain's, about 95 µs and not 41. The floor the budget comes to is then about 0.275 ms and not 0.22, and
what was written as 0.32 to 0.38 ms after W1 to W6 is 0.37 to 0.43, against LMDB's 0.25 to 0.34, which was
read with LMDB paying its own calls. The budget's figures for hardwood after W3 were an estimate that assumed
runs; LMDB's were readings. That is the correction, and the reading below is what replaces the estimate.

**What it does to the checkpoint.** design.md ("A commit's pages are taken in runs") has a checkpoint sync
every page written since the one before, and that sync's cost turns on where the pages lie far more than on
how many they are. Steps scattered over the file are paid for there as well as in calls.

**The reading was taken on 2026-12-14** ("LMDB's own calls counted", below in this section's later entries):
LMDB pays 31.5 calls a step's commit to the door's 25.6, so the calls are not what stands between the two, and
the ways below are for hardwood's own sake. What was asked for, as written then:

**The reading, before anything is decided.** At W3's head, with timers placed: the time a step spends in calls
that write pages, and the time of the checkpoint that follows a thousand steps, on a database brought to its
steady state by the reading's own step; and the same for LMDB (its sync is its checkpoint). The count beside
each: calls that write pages a step. If LMDB pays what hardwood pays, the calls are not what stands between
the two and the ways below are weighed for hardwood's own sake. If it does not, one of them is owed to the
claim.

**The ways: one refused where there is a choice, one sized, none taken.**

1. **Short-lived pages kept apart from long-lived ones**: the way to take if the reading says the calls are
   owed. A commit's root, its branches and its chain pages are written again within a few commits; its leaves
   are not. Placed in a region of their own, taken in order and come round to again, the short-lived pages of
   a commit are a run, and no page is moved. The leaves still go one to a hole. For the step that is its 14
   branches and the chain in a call or two and its 25 leaves in 25: about 27 calls for 39 pages. It also puts
   the pages a checkpoint must sync most often side by side. Sized by the kernel's writer (2026-12-09):
   - The place a page is given is asked for where leaves are written and where branches are, so the caller is
     the level, and a commit takes two sets of runs.
   - A page waits under the commit that stopped using it and comes free once nothing holds a commit before
     that one: the checkpoint before the newest, every reader's slot, every kept root. So the region comes
     free in the order it was written but in steps, as checkpoints pass, and holds every short-lived page
     written across two checkpoint intervals, about fifteen a commit.
   - A reader that stalls, or a backup's kept slot, holds all of it. So the region has a bound, and where the
     next place round is still held a commit falls back to the holes or the file's end.
   - A stretch of the region come free is an extent like any other, which the leaves' policy takes first as
     it stands. Leaves are kept off it: the smallest extents first for leaves, or the region marked its own.
   - A branch over leaves that do not change lives long and is stepped round: one run more.
   It is a piece of its own, bookkeeping, the kernel's writer's, after W3b, and is not cut before the reading.
2. **A commit's pages from the end of the file, and the holes left to the vacuum** (#194). One run a commit.
   The file grows by what steady work leaves in holes until the vacuum moves the tail into them, so the vacuum
   becomes part of every database's cost, and a page moved costs more than the call it saves: a write, a sum
   and its parent written again. It wants a bound on how far the file may grow before holes are taken.
3. **Pages written through a map of the file: refused on Linux and macOS** (2026-12-09), by design.md's fifth
   principle, that no option can corrupt, which has no writable map for the reasons LMDB's own has. A stray
   write through a writable map changes the database, where there the map is read-only and such a write
   faults. And a write the system cannot make, a full disk or a file cut short, is then a fault delivered to
   the process and not an answer a commit can refuse and give back, and a write refused part-way and given
   back is held by tests now. There a call's write and a read-only map of the same file agree, so nothing is
   owed for which those two would be the price; what a writable map would save is the calls, which the first
   way recovers most of with neither given up. Windows is the other case and is not this way: design.md ("On
   Windows a file is read the way it is written") has the data file written and read through views alone,
   because there a view and a file call need not agree, so both costs are paid for correctness and not for
   speed, once that path is built. A step's calls are then counted on Windows as what that path makes them,
   and nothing here changes it.
4. **The holes, and the calls counted.** As W3 leaves it, with the budget corrected as above, and the same
   paid again at every checkpoint's sync.

A read of a page already in memory costs the same wherever the page lies; a cold read's locality is a smaller
thing, and E2 did not read it.

### W3b. The chain's pages in the last run's call

*Bookkeeping.* Writer: the kernel's. After W1 and W3 are on master: W1 changes `write_space_after` again.

**What is wrong.** A commit's pages of the space chain go out by a call of their own, a call a commit that
W3 leaves.

**What to do.**

1. The order: W3's build writes its pages (`put_out`) before `write_space_after` lays out the chain, and the
   chain's bytes are known only once its pages are taken. `put_out` moves after the chain is laid out, and the
   chain's pages go into the same map of pages, written with the tree's runs. Neither is synced or named before
   the record, so the order between them changes nothing a crash can see; the crash simulation is what holds
   that, and it is run with the order changed before anything else is.
2. The place: the chain's page is taken by `space.take(1)`, the smallest free extent, so it lies apart. It is
   taken instead where it is free past the end of the commit's last run, and by `take(1)` where it is not: a
   new operation of the space, with its undo, which W2's count from cuts reads.

**What closes it.** The count W3's `runs.rs` has: a steady step's calls fall from its runs and its chain pages
to its runs alone, wherever the page past the last run's end was free, and the test says how often that was.
The bytes of the file after the commit are the same as before the piece but for where the chain's pages lie.

### W3c. A commit's long values in its runs

*Bookkeeping.* Writer: the kernel's. After W3b.

**What is wrong.** `Db::spill` (`tree/build.rs`) writes a value too long for a cell at once, by
`write_spilled`, a call a value. `place` has put its pages among the commit's runs already, so values that lie
side by side, and a value beside a run of tree pages, each go out by a call of their own. The reviewer's
`written.rs` found it on master (checks/page-written-once): seed 0, commit 0 writes pages 1 to 2, then 3,
then 4 to 5, in three calls. elmdb's rows past a quarter of a page are such values, so it is a call for each
such row a commit writes.

**What to do.** The value's pages go into the commit's map of pages, the last padded with zeros, and
`put_out` writes them with the tree's. The store's write of a run sums and believes only the pages that
carry a sum: a value's pages carry none, and are held by the hash in the cell that names them.

**What closes it.** `cost.page-written-once`'s "pages that lie one after another in one call", over values
too. Its count, written before it is read: the calls a commit makes are the runs it counted, values
included, which is `runs.rs`'s figure with long values in the workload.

**Asked of it, by the measurer.** A value put and put over in one write, and one put and deleted, write no
page of the first; a spill writes a value's pages as a commit does, and a value read back after a spill is
the store's; and the pad is zeros in the file, by a read of the last page's bytes past the value's end.

### W4. A write that begins without listing the directory

*Protocol.* Writer: the kernel's, the model first. After W3, or beside it.

**What is wrong.** Every write's `Hold::look` calls `readers::look`, which calls `System::others`: in the real
system `fs::read_dir` over the database's directory, to learn which processes have a lock file of their own. The
directory holds the journal's segments as well. So a write's begin is 87 to 93 µs with 19 segments, all but 2 µs
of it the listing, and a whole write that asks nothing is about 25 µs once a checkpoint has trimmed them to one or
two. On LMDB a write that asks nothing is 2.4 µs.

**What to do.** A membership word in the lock file's memory (`kernel::lockfile`):

1. A process that attaches makes its own lock file, then adds one to the word, and only then may any of its
   readers mark a slot. A process whose own file is forgotten (`System::forget`) adds one as well.
2. A writer keeps the list `others` last gave it and the word's value when it asked. Under the writer lock it
   loads the word: if it has not moved, it looks at the slots of the processes it knows and asks the system
   nothing; if it has, it lists again and keeps the new value, loaded before the listing.
3. Nothing else of the look changes.

**Before code.** A model, in `crates/models/src/reclaim.rs` or beside it: a writer that skips the listing while
the word stands, processes that attach and go at every step, readers that start in a process the writer has not
listed. The property is `reclaim.no-reuse-under-holder`'s: no page is given out again while a reader that holds a
snapshot can read it. The rule to break alone: the word is added to before the first slot is marked. The argument
to hold the model to is the one `readers.rs` makes for a block made during a look: a slot marked after the look
loads a number no older than `newest`. plan.md's open question on which rules a reader's start needs is decided
with this model or before it, not after.

**What closes it.** `cost.write-begins-without-a-listing`: a model, and a count on the simulated system that 100
writes with no process attaching or going call `System::others` once.

**How it is measured.** Begin falls to a few microseconds, and a write that asks nothing with it.

**Traps.** A process that dies leaves its file; the word does not move for a death, and need not: the dead
process's slots are still looked at, and expire by their leases. A recovery raises the generation, and a process
that attaches again is a process attaching. The word must not wrap into a value a writer still holds: 64 bits.

### W5. A leaf a write changes is kept as its page's bytes

*Design first.* Writer: the kernel's. After W3. The largest piece: it takes in what W3 leaves.

**What is wrong.** `Db::load` turns each page a write changes into rows: a vector for every key, put together
from the page's prefix, and a vector for every value. 40 pages a step, 4 µs each, and all of it dropped at the
commit's end (190 µs). Then the leaf is cut, built into cells and laid out again from the rows. A leaf of 51 rows
that one row was put into costs about 45 µs from load to written. plan.md owes it as "The tree as first written
is right before it is fast".

**What it should cost.** Measured on 6,474 leaves of the door's own file, 51 rows each:

| How the leaf is written again | µs a leaf |
| --- | --- |
| As now | about 45 |
| Its cells left in the page's bytes and merged with the change through `leaf::Writer` | 3.9 |
| The row put into a copy of the page where it lies | 1.4 |

The third is: copy the page; move the cells below the new one down by its length (`copy_within`); write the cell;
move the slots after it on, each lowered by that length; raise the header's count; sum. design.md has it that a
leaf has one way to be written, so a change in place must leave exactly the bytes `leaf::Writer` lays for the
same rows, and passing `Leaf::whole` is less than that. On those leaves a row put in at the middle, before the
first and after the last, 18,833 in all, came to the writer's bytes in every one; 589 more had no room and are
the writer's to cut. That is a scratch program's word and no check in the tree: the check is below.

**What to do.**

1. Write the design note first, in design.md under Trees and Operations, and have it reviewed: what a leaf under
   a write is (its page's bytes, copied once when first changed, and shared by a savepoint until changed again);
   when a change is made in place (the prefix stands and there is room); when the leaf is written again through
   `leaf::Writer` from cells borrowed from the old page (the prefix must shorten, or there is no room and it is
   cut); how a delete is made (the cell taken out and those below moved up, so the leaf stays as the writer lays
   one); what of a written tree is promised (how full a page is, which pages are joined, that a leaf's prefix is
   the longest its keys share) and which checks hold each (`owed.rs`, `stamps.rs`, the golden files).
2. Build it for leaves, behind the calls `get_in`, `put`, `delete`, scan and count already make of a node, so
   nothing above `Node` changes. Branches after, the same way: an entry's child, checksum, count and hash are of
   one size, so a child written again is an overwrite in place.
3. Take `Db::load`'s rows out last, once nothing reads them.

**Before code.** No protocol changes: the file's bytes are a leaf's as now. The simulations that hold
`tree.matches-reference` and `tree.matches-lmdb` are the definition, with the fuzz target over a page's bytes
(`file.any-bytes-safe`).

**What closes it.**

- Byte for byte: a leaf changed in place is the bytes `leaf::Writer` lays for the same rows under the same stamp
  and prefix. A property test in the format or the kernel, over drawn leaves and drawn changes: a put, a put
  over with a value longer and shorter, a delete, at the first place, the last and between, a key that goes on
  elsewhere, a value that lies elsewhere, a leaf left empty. And the same as an assert where debug assertions
  are, as step 3 has it, so every simulation holds every leaf it changes in place to the writer.
- `cost.run-by-what-it-changed`, the rest: a put into a leaf of 10 rows and into one of 200 copies out the
  same pages and hashes the same rows.
- The reading. A count of allocations is not asked for.
- The bytes a put moves (the note's count, #330): in a leaf held past a page's size, at most a page, with what
  a halving copies counted in it; the most one put moved and the total, at 1,000 and 10,000 rows of 130 bytes
  put in no order, beside the same on the path of rows, whose Vec's growth is counted the same way, and beside
  it the bytes that path copies into each row as it is made.
- What a big scattered write writes (asked by the kernel's writer, 2026-12-10). A run's buffers, halved in
  memory, sit near seven tenths full where rows were packed, and the write's bound counts a run as its pages:
  so a write of scattered keys comes to the bound sooner and spills more often. A count on the simulated
  system, by bytes and by rows (`Db::write_by_rows`): a write of scattered rows several times the bound, and
  for each the spills made, the pages written, and the pages written more than once in the commit. Written
  before it is read: spills up by about four tenths, pages written in the file no more than a tenth up. If
  pages written twice rise by more than the spills do, the bound weighs a run by its bytes and not its
  buffers, or a run is packed before it is spilled, and which is decided by the count.

**How it is measured.** The step falls by about 0.6 ms, to about 0.35 ms with W4 and W6.

**Traps.** A savepoint shares nodes by a count of references and copies where changed
(design.md, Savepoints): a page changed in place must be the write's own copy, never one a mark still holds. A
write spills nodes past a bound (plan.md, "The bound on a write's nodes in memory"): a leaf as bytes spills as
its page. A value that lies elsewhere stays where it lies (`Value::There`). `owed.rs` holds how many pages a tree
may need: a leaf changed in place is not evened with its neighbour, so read what `owed.rs` promises before the
note says what is promised.

### W6. What a commit stops using, and its record

*Bookkeeping.* Writer: the kernel's. After W5.

**What is wrong.** `left()` finds what a commit stops using by walking the commit before again along every page
the write read: 100 µs a step. The record and publishing are 65 to 76 µs, where hashing a record of that size,
lifting its rows and appending it is 15.

**What to do.** Note each page as the write replaces it: a node loaded from a page that is then changed has
stopped using that page. Find what the record's 50 µs is before changing it: `tree.done()` is copied whole
(`to_vec`), and the ops are built from it.

**What closes it.** `cost.run-by-what-it-changed`: pages read at a commit do not grow with pages the write
read and left alone. What is noted is held equal to `left()` at every commit, as step 3 has it.

**Traps.** What is noted is the write's, and is taken back with the write: a mark rolled back takes back every
page noted since the mark; and a commit refused leaves the write standing with what it noted, so committing it
again notes nothing twice. A page noted, then its node changed again, is noted once. A node spilled and read back is a
page of this write's own and never one the commit before used.

### W7. A follower applies what it read

*Bookkeeping.* Writer: the kernel's. After W1 is in; beside anything else.

**What is wrong.** A writer that follows another process's commit rebuilds the whole of the space. `adopt_space`
(`tree/chain.rs`) makes a new `Space` and gives it every free extent and queues every extent that waits, and
`read_chain` builds both lists whole from `Space::as_said` even where it read no page. With two processes writing
in turn, each write's begin costs the whole of the free space: what W1 took out of a commit, paid at the begin.
One process alone never sees it, and no reading here has two writers.

**What to do.** A follower that stopped at a page of exactly its own commit has the space as that commit said it
(what it has, with what changed since undone, which is nothing under the writer lock with no write open). It
does what each page it read says to the space it has: `give` and take for what came to be free and stopped,
`queue` and what releases for what waits. Reaching the chain's first page it builds from nothing, as now.

**Before code.** Nothing is modelled: what is read and when is `space_log.rs`'s, unchanged. The rebuilt space
stays as the definition, where debug assertions are: what applying comes to equals what rebuilding comes to,
compared in memory.

**What closes it.** `cost.run-by-what-it-changed`, over two processes: a write that follows one commit looks
at the same number of extents in a file with 100 free extents and in one with 10,000. `followed.rs` holds what a
follower comes to.

**Traps.** What is leased and held out is this process's own and is held out again after following, as now. A
recovery, and a follower that finds no page of its own commit, still read the whole.

### W8. A join that would cut back where it was joins nothing

Writer: the kernel's. A change of shape, measured: its first run (2026-12-09) showed it is not bookkeeping.

**What is wrong** (found 2026-12-09 by E2's reading: a settled commit of one key at 4 KiB, 2 million rows and
keys of 64 bytes wrote six tree pages for a path of five). A node that overflows is cut into two even halves,
and each half then takes a longer prefix than the pair it was cut from, so it weighs less than it was cut as:
20 rows of such keys weigh 2,059 at the pair's prefix and 2,040 at their own, under the half of 4,096 below
which a node counts as small. So a later commit that loads either half takes it for small, joins it to its
neighbour, finds the pair over a page, and cuts it back into the same two halves: a neighbour read and a page
written, for nothing, and again at every touch. Over a thousand settled commits of one key at 2 million rows,
1.6%, 2.0% and 8.1% wrote a page past their path at keys of 8, 16 and 64 bytes (E2's extended reading), which
counts this waste and the rebalances below together.

**What is not wrong.** A small node beside a much fuller one is evened with it, once: 38 rows beside 60 made
49 and 49, a page written past the path, after which neither is small. That is the half rule doing what it is
for, and it stays. So is a pair of 38 and 39 rows cut 39 and 38: the cut takes the first row at which the
first page reaches half the bytes, so the new split is the more even, and it is made once.

**What to do.** Settling a small node cuts it and its neighbour aside, as the write would: leaves by their rows,
branches by the entries the write gives them, each first under the separator its parent has for it, and an
entry that holds nothing left out, as `weight` leaves it out. Where the cut gives back the boundary already
there, nothing is joined and the neighbour is not written. The floor stays a half, so the narrowest tree and the
golden pages do not change.

Two rules written on the way came out on evidence (#306). A skip also where the boundary there is as even as
the cut's: over 36 shapes of tree (20,000, 30,000 and 50,000 rows; keys sharing 0, 1 or 2 leading bytes; keys of
8, 16, 32 and 64 bytes) no count moved with it, its `<=` made `<`, or it taken out, since a split the cut would
only move is moved once, to the more even. And two branches joined anyway where a page at their edge was small:
its mutants survived, and where it acts it brings the waste back, since the branches joined are settled again,
their children are left as cut back, and the two are cut where they were.

**Why it changes shape.** The old rule leaves a joined pair as one node in memory, so a small node after it
joins all of it and three are cut together; with the pair left alone the third joins its own neighbour. The
same 76 rows are 18, 38 and 20 by the old rule and 17, 25 and 34 by this one. The reference holds no pages,
an ordered map for each tree, so nothing of it changes. Measured (`crates/kernel/tests/joined.rs`): over four
seeds of 300 commits of puts of 8 to 400 bytes and deletes on 4,000 rows, the tree is never higher than by the
old rule, and at the end at most a page in a hundred larger (662 pages against 660); with every second key of
30,000 deleted, a hundred to a commit, at most two in a hundred (300 against 297 at keys of 16 bytes, 593
against 591 at 64), at the same height. That is the price of the piece: a pair left as it is where the old rule
cut three together.

**Why not a wider band** (a node left alone between a quarter and a half, which this piece first said). A
half's own prefix makes it lighter than it was cut as by up to the prefix's limit a row, so no line set once
clears every pair; and a tree that only shrinks could then sit a quarter full.

**What it leaves.** The neighbour is still read at every touch of such a half: the write is saved and the read
is not, since whether the cut gives back the boundary turns on the neighbour's bytes. Two ways to save it,
neither taken unless the count below and the step's reading say the read costs. The node says it is a half
already settled: a bit in the page's header, so a change to the format with golden pages, and stale as soon as
the half's rows change, so every write of the page finds it again. Or smallness weighed at the prefix the
separators beside the pair give, which are in memory on the path: cheap and no change to the format, but it
narrows the reads without ending them, since an evened cut's second half may fall a cell short, and it moves
which nodes are small and so the shapes: a piece of its own, measured, after this one.

**What closes it.** Counted on the simulated system, before the reading (`crates/kernel/tests/joined.rs`):

- *The line between waste and a rebalance, at every join*: no node joins made is cut, as the write cuts it, at
  just the places where what was joined met, which writes again the pages that were read. It is asserted in
  `settle` in a build with checks, on each node as it finally stands, so every test that builds a tree holds it;
  the old rule counts it instead (`joins_cut_back`): 189 over the seeded runs, and above none on every settled
  tree, asserted. "A commit past its path leaves no node it wrote small", first written here, is false of a
  rebalance: a large row where the cut falls, or a half's longer prefix, leaves one under half.
- *The waste does not come back*: the same thousand commits of one key made five times over six settled trees
  of three levels, three at 20,000 rows where the old rule's waste is at branches and three at 30,000 where it is
  at leaves, both asserted reached. From the second pass each commit writes exactly its path, asserted; the
  first passes write past it 0, 0, 0, 1, 2 and 3 times, each the evening of a small node beside a fuller one,
  which leaves nothing it wrote small, asserted. The old rule's last pass writes past its path 101, 62, 89, 31,
  23 and 23 times.
- *The read that is left*: how many neighbours each pass reads beside a small node (`neighbours_read`), and how
  many small pages each settled tree keeps, said for both rules. They are the same under both: 101, 62 and 89
  reads a pass beside 3 small pages at 20,000 rows; 31, 23 and 23 after the first pass beside 18, 19 and 49 at
  30,000. The write is saved and the read is not.
- *The shape is no worse than said*: no higher than the old rule's after every seeded commit, at most a page in
  a hundred larger at the end of each seeded run and two in a hundred with every second key deleted, all
  asserted, and the two-fifths floor `account.rs` asserts holds as it does now. A run of 2 million rows with
  every second key deleted, before and after, is the reading's.
- Hand mutants: the skip off at leaves or at branches, the end of the tree taken everywhere, and the assert's
  condition made false are each caught. Where a node made by joins is joined again to the one before, a further
  assert holds that its first part was passed over unweighed, a page not read or a node that held nothing, which
  is the only way the loop reaches it (account.rs reaches it).

**How it is measured.** The step, which pays the page wherever a put lands on such a half. E2's reading again:
its rate of commits past their path falls to the rebalances alone, and the figure expected is written beside
it before it is read; its entries a branch and heights are read again, since the shape moves.

Read at 2 million rows of 4 KiB pages, on #306's 09bd025 (throwaway #316, runs 48439665669 and 48443329792), each
figure expected written before its run. Of 1,000 settled commits of one key, the rule as built writes past the
path in 0, 0 and 6 at keys of 8, 16 and 64 bytes, where the old rule does in 16, 20 and 81, #285's figures. On
the tree halved by deletes, the same height under both, the same 1,000 commits made again write past the path in
none, where the old rule does in 15, 12 and 12 at every pass. The tree is smaller than the old rule's, not larger:
98.7%, 96.4% and 99.97% of its pages.

What the reading shows and the rest of this entry does not say: a tree that has shrunk is settled as it is
touched, not when it shrinks. The first commit to meet a leaf that deletes left small joins it, once, under
either rule: 62 and 54 of the first 1,000 commits on a tree just halved at keys of 16 and 64 bytes, and 100 and 58
of 1,000 on keys not met yet. That is not W8's doing, but a step timed after a large delete pays it.

### W9 to W11. What a commit asks of a file's length

Writer: the kernel's. Found 2026-12-11 by the count #380 was owed, taken as a test since the measuring program
does not end on a desk (`crates/sys/tests/counted.rs`, #388).

**What was read.** A commit that changes one row of a tree of 2,000 asks two files their length, where none was
written before the run. No write asks, which is what #380 says. The two are the kernel's: `Store::measure` as a
write opens (`commit.rs`, `ready`), and `Journal::append` asking its segment's length for room. A commit that
grows the data file asks twice more: `Store::room_for` asks before it grows, and the file that grows asks again.
A commit that changes every fifth row asks the same two: a commit's asks do not rise with its writes.
On Windows a commit asks five: its few reads are of what no map covers there, and each copy asks, which is a piece of its own after these.

The rest as read: one row is two or three writes of 16,574 bytes, four pages and a record of 190. Every fifth row
is three or four writes of 288,032 bytes, where ten or more was written: 70 pages that lie one after another go
out in one.

Three pieces, in this order, each with the figure #388's test is changed to hold after it:

- **W9. A grow is handed the length `room_for` read.** Bookkeeping, in sys and the store: the length is asked
  once, and held equal to an ask in a build with checks. After it: two asks a commit, and three where it grows
  the data file, from four.
- **W10. A segment's length is known once it is opened or readied, and kept.** Only the holder of the writer lock
  appends, and nobody changes a segment's length but by readying it; that a mend or a recovery that cuts a segment
  is no exception is checked before it is written. Held equal to an ask in a build with checks. After it: one ask
  a commit, and two where it grows.
- **W11. A write opens without measuring the data file.** A protocol piece: another process may have cut or grown
  the file while it held the lock. It needs a word of the lock file that says the file's room, or who held the
  lock last, and its model comes before its code. After it: no ask for a commit that does not grow, and none for
  one that grows the file itself.

**Landed, each as written, in a release build.**
- **W9** (#398): two asks a commit, and three where it grows.
- **W10** (#401): one and two.
- **W11** (2026-12-11): no ask a commit and none more where it grows, and one where another process's commit came
  between. A commit that seals a segment asks two more, the old segment's and the new one's, and the new one's
  making asks once, now apart from the grows, which ask nothing. It is a word of the lock file that counts the
  takes of the writer lock (249), a take that finds it as its own last take left it trusting the length its store
  knows; `models/room.rs` (#405) holds the protocol, and `checks/tests/measured.rs` holds it on the simulated
  system, after another's commit, a panic and an abandoned write.

### W12. A copy out of a segment within the length its open knows asks nothing

Writer: the kernel's. The reader's piece of W10: a file read with no map asks its length before every copy
(`Handle::copy_out`), so a check of the journal asks as many lengths as it makes copies. Read 2026-12-11
(`crates/sys/tests/counted.rs`): three asks a read through an open that writes nothing, one for each copy.

**Landed (#408, 2026-12-11), as written:** a read through an open that writes nothing asks nothing, from three, in
a release build; a build with checks asks once a copy, as before, and asks again only where the read came back
whole and asking first said past the end. A copy past a cut asks once, for the fault. A read of nothing and one
ending past `i64::MAX` ask first, since no read answers them.

**What a read through an open that writes nothing copies, read with it** (2026-12-11, #389): over a tree loaded
in one commit and synced, with one to three commits of one row after it, each synced before the next, and the
writer closed, a read copies the last record and eight bytes out of the journal, 198 bytes in three copies, and
nothing out of the data file: as written before the run, and as design.md says. With no commit after the load no
record vouches for a place, and a read copies the whole journal, 252,257 bytes.

It was first read in a build with checks alone, 252 KiB a read at every case, and sent to the kernel's writer as
a defect. It is none: in such a build `Unlocked::check` reads the whole journal again at every read, to hold what
it read on to it, and a count taken at the system has that reading in it. The test holds each build's figures
apart. A count at the system is taken in a release build, or says what a build with checks adds.

### What a large value put whole writes

Counted 2026-12-11 for the kernel's writer, who asked before anyone guesses at a piece for the three unsynced rows
(`crates/sys/tests/counted.rs`, #389): a text of 18,800 bytes put again at every commit, over a tree of 2,000
rows. Each figure was written before the run and read as written. A commit writes 36,864 bytes to the data file,
nine pages: the value's five and four of the tree and the space kept. It writes 18,890 to the journal: the record
carries the value whole, and 90 bytes of its own. So the text goes out twice a put, 55,754 bytes for 18,800, in
two to four writes. The counts are the measurer's; a record that names a value's pages and does not carry its
bytes is the kernel writer's piece, a change of format, its model first.

**The work of that put, split** (the same test; asked for by the kernel's writer before a piece is chosen).
Written before the run: two pages turned into rows, none copied out of the file, 60 asks of the allocator or
fewer. Read, every put the same but the allocator's by a few:

- one page turned into rows, and one held to its structure;
- three pages copied out of the file, 12,288 bytes, where none was written: which three is not yet said;
- some 500 asks of the allocator, for some 350,000 bytes: nineteen times the value. By size, in one put: 8 asks
  of 16 to 32 KiB, 145,568 bytes, the value copied seven or eight times, and one more of 32 KiB; 19 of a page's
  size, 81,744 bytes, two for each page written; 124 of 128 to 255 bytes, 66 of 64 to 127 and 214 of under 16,
  rows and keys. (A release build's. A build with checks asks twice as often, 1,030 times for 570,000 bytes,
  which was read first and is not what a put costs.)
- 21 checksums of 28,672 bytes through the file's own sum.

So what a put of a large value costs over LMDB's is not bytes written but copies: of the value, of each page it
writes, and of a leaf's rows. The test holds these as they are today.

What the count does not say: that the bytes are where the time is. LMDB at 16 KiB writes the value's two pages
and its path, more bytes than this. The floor's count of the same row has the door turning pages into rows and
calling for pages several times a page written, which W5 and W6 began on.

### W34. A long value is hashed once

**2026-12-13, by the measurer.** Found in the profile of a paired side's load, some twenty minutes of one core on
an M1 Pro: BLAKE3 is 43 parts in 100 of it (1,725 of 4,022 samples), in three places a third each. A value too long
for a cell was hashed where it is put, for its row's part of the content hash (`lift`, 595 samples); again where
the commit writes its pages, to say its hash in its cell (`Db::spill`, 590); and whole each time it is read back
(`Db::spilled`, 564). The kernel's BLAKE3 reads 600 to 780 MB/s on that processor, and a compression function
that reads its words by a table and moves none read the same, so what there is to have is in hashing fewer bytes.

**The piece** is the second of the three. A value longer than `LIFTED` is hashed where a put, a load or an append
that still fits a cell brings its bytes into the write, and held with what it hashed to (`Value::Hashed`): its row
is lifted by that hash, and the commit says it of the pages it writes. A value is the 40 bytes it was, a row 64
and a node 112, measured both ways. What is made of a value and more bytes is hashed anew, and a leaf held as its
page's bytes keeps nothing of a hash for a value in a cell.

**Written before it** (`6c20c8c`, a count case failing): the blocks the hash's compression function is given,
counted by a build with checks in a program of one test (`crates/kernel/tests/hashed.rs`). A put of a long value
and its commit hash it 5 times in a build with checks and 3 in a release build (the put, the commit's spill, the
journal's chain over the record that holds it, and two checks that lift every row); 2 after, in both. The load's
processor time 14.7 parts in 100 shorter, give or take 2, and the hash's share of it from 42.9 to 34. The three
rows with nothing synced: no change, within 1 part each.

**Read:**

- The count: 2. "1360 blocks more for 16384 bytes more, which hashed once is 272" before.
- The load, two sides of the paired measure loading the same trace at once, one of master with W32 and W33 and one
  of that with this: 1,217.01 s of a processor to 1,046.61 s, **14.0 parts in 100 shorter**; 1,447 s to 1,255 s by
  the clock, 13.3. Within what was written. The hash's share was not profiled again.
- The rows are not read. They were timed in the same run, the step's row in eleven seconds of it, while hand
  mutants of another piece were compiling on the machine: the step read 2.4 parts longer by pairs, by quarters
  of those seconds 0.9, 0.9, 3.3 and 2.1, and the two replies 0.7 and 1.9 shorter. They are read again with
  nothing of the measurer's beside them, and until then nothing is said of them.

**Mutants, twelve by hand, all failing a case:** the commit hashing what it writes whatever it was given; a put
bringing its value unhashed, and a load; hashed from its length and not past it; never hashed where it is
brought; the row lifted by hashing its bytes again; hashed of all but its first byte; the commit saying no hash;
what it hashed to carried over an append that still fits a cell; one hashed never too long for a cell, and taking
a cell whatever its length; one hashed weighed as no bytes in what a write holds. Two lived until a case was
written for each (`appends.rs`): the hash carried over an append, which only a leaf held as rows on pages of 16
KiB can show, a leaf held as bytes having such a value in a cell with nothing of its hash; and the weight.

**What is left of a long value's hashing:** the read back, a third of the load's, where a value read is to be
believed as kept bytes by its first page, its length and its hash, as a page is by its sum, which is a design
note and a claim before it is a piece; and the journal's chain over a record that holds the value, the second of
the two hashings a put still has.

### W13. A put copies its value once

Writer: the kernel's. Bookkeeping: what is written to the file and to the journal is byte for byte as before,
held by the sim's log of writes against the build before it. It is the piece for the gate's open row, the text
put whole, which W5 and W6 did not move.

**Where the copies are** (2026-12-11, the measurer's: every ask of 3,000 bytes or more in one put of the
18,800-byte text, each with the stack that made it, in a release build with symbols). The value is copied whole
six times, and a seventh as its pages are gathered:

1. `tree/write.rs`, `put`: `Value::Here(value.to_vec())`, handed to the change.
2. `tree/laid.rs`, `try_change`: cloned into the leaf's held rows.
3. `tree/write.rs`, `put`: `Done::Put { .. value: value.to_vec() }`.
4. `commit.rs`, `write`: the list of what was done cloned whole, each `Done` with its value.
5. `tree/build.rs`, `reached`: cloned as the values that lie elsewhere are collected (`Laid::value`).
6. `tree/laid.rs`, `with_placed`: cloned as the leaf's rows are collected (`Laid::value` again).
7. `tree/build.rs`, `put_out`: the run's pages gathered into one buffer that grows by doubling, five asks to 32 KiB.

And a page's size: five from `out_bytes`, a page made for each of the value's five; three from `Store::page`,
the three pages copied out of the file; three from `try_change`, a leaf's page cloned to be changed; two from
`with_placed`; and one or two each from `write_branches`, `write_space_after` and `write_below`. The record's
encoding asks for nothing of that size.

**The piece.**

- A value in memory is shared and not owned: `Value::Here`, `Done::Put` and a leaf's held rows hold one `Rc` of
  the bytes the put copied. Copies 2 to 6 become a count raised.
- A run of pages a value spills to is laid straight into one buffer of its exact length: no page made for each,
  and no gathering by doubling.

**Written before it is built**, for a put of the 18,800-byte text, a release build: asks of 16 KiB or more, 9 to
2, the put's one copy and the run's buffer; asks of a page's size from `out_bytes`, 5 to 0; all asks, some 500 to
under 100; bytes asked for, some 350,000 to under 80,000. The record's encoding stays a copy, and the entry says
so. `crates/sys/tests/counted.rs` holds today's figures and is changed to hold these.

**Built, its first part (2026-12-13, by the measurer, the owner having said the piece is the measurer's).** The
figures above were written when a put asked some 500 times for 350,000 bytes; by this date, W14, W21, W24 and W26
behind it, a put of the 18,800-byte text asked 135 to 151 times for 257,552 to 262,504 bytes, and copied its value
whole five times: `write.rs` for the row the write holds, `laid.rs` for the row held beside the leaf, `write.rs` for
what was done, `commit.rs` for the list of what was done, and `laid.rs` as the leaf is built. `Value::Here` and
`Done::Put` now hold one `Shared`, an `Rc` of the bytes the put copied, and the other four count it. **Written
before it** (`c8356fa`, the test changed first and seen to fail in both builds): four asks and 75,200 bytes fewer,
131 to 147 asks for 182,000 to 187,500 bytes, the pages and the journal's bytes unmoved. **Read:** 131 to 147 asks
for 182,540 to 187,452 bytes. A build with checks was written the same 75,200 fewer and asks 165,000 fewer, its
checks having copied the value too: missed. **Not written before:** a commit that writes every leaf asks some 400
times fewer, 3,228 to 3,238 where 3,605 to 3,650, a row's value shared where it was copied. **Found on the way:** an
`Rc` made for a row with no value, which is most of an index, cost a flush that folds 150 asks more than before the
piece; no bytes are held as nothing. Four mutants by hand, each failing two count tests in both builds: what was
done copying the value, the row the write holds copying it, a shared value copied when cloned, and no bytes asked
for as a buffer.

**A defect of the piece, found by CI and not by its writer or its reader (2026-12-13):** `Load::held`, what a load
says it holds to the byte, counted a value by its length where it had counted a vector's capacity; a shared buffer
is asked for at two words more, to the next whole word, and
`what_a_load_says_it_holds_is_what_dropping_it_gives_back` failed at its first row, 269 said and 292 given back.
`Shared::asked` says it and `held` uses it. So the piece costs a load 16 to 23 bytes for each row it holds with a
value, which is said here and was not.

**What it is in time:** little. The four copies are 75 KB of a flush that takes 24 ms for 7,500 acts; the piece is
for the count and is not what the reply rows wait for, as this track said. **Its second part is not built:** the
value's pages laid straight into one buffer of the run's length, which takes the five pages of `out_bytes` (20,480
bytes, five asks) and leaves the run's own buffer. Written for it now: five asks and 20,480 bytes fewer for the same
put, 126 to 142 asks for 162,000 to 167,000 bytes.

**W27. The row a change replaces is hashed where it lies (2026-12-13, by the measurer).** Found reading
`Laid::change` for the hash a desk's sample put under it (4.2% of the reply appended to, at a tenth of the shape):
to take out of a leaf's hash what the replaced row had added, it built the row's key (`Buffer::key`, a concat) and
copied its value (`Buffer::value`), and hashed those. The key is the one the place was found by, and the value's
bytes lie in the cell, or are held beside the leaf, or are named by their hash. **Written before it** (`8f5bed2`,
the test changed first and seen to fail in both builds; replacing changes counted by a plant, reversed): two asks
fewer a row replaced, 404 a commit of the every-leaf case, 2,824 to 2,834 in release and 24,938 to 24,974 with
checks; no other count moves. **Read:** 2,824 to 2,834 in release, as written; 24,936 to 24,972 with checks, 406
fewer. **Missed: a reply flush that folds asks some 140 times fewer**, 2,055 to 2,074 where about 2,200, and why:
the plant's counter was read once after every flush had run and not flush by flush, so the folds' replacing changes
were laid to the flushes before them. **Corrected (2026-12-13, found by W28): a reply flush that does not fold, and
the large put, were written here as unmoved, and are not.** Read at this piece's head, in release: a reply flush 264
to 267 asks where 272 to 275, and the large put 125 to 142 where 131 to 147. The same plant, read wrongly; both are
within the ranges the cases held them to, which is why no case said so. **Mutants, six by hand:** the key built
again and the value copied again fail the count cases in both builds; nothing taken out of the hash, and a value in
its cell hashed as a long one's hash, fail seven count cases with checks and a kernel case. **One survived every
case:** a value held beside the leaf hashed as its stand-in, whose hash is zeros. No case compared a leaf's hash
with its rows' after a change; the randomized leaf case now does, after every change, and the mutant fails it. A
sixth, the held values looked for without first asking whether any is held, no case could tell, so the asking is
removed. **In time: not read.** It is one hash and two asks of each replacing put; the reading is the next run of
the rows on CI.

**W28. A put's tree and key are held once and shared (2026-12-13, by the measurer).** Found in the sample of the
reply appended to, `did` at 3.0 to 4.5% of a flush: every put and delete cloned the tree's name and the key for what
was done, cloned both again to look in the keys done since the mark (a map of pairs), and the commit cloned both
again with the list. Six asks, of which one is needed. `Done::Put` and `Done::Delete` now hold the two as `Shared`,
and the keys done since the mark are kept by tree and then by key, each looked for by the bytes the caller passed: a
key done again asks for nothing, a new key for its bytes once, a tree's name once a write. **Written before it**
(`6f85365`, three count cases changed first and failing in both builds; puts counted by a plant read at each
section's ends): five asks fewer a put, two more a write. **Read:** the every-leaf commit of 200 puts 1,826 to 1,836
in release and 23,938 to 23,974 with checks, both as written; a flush that folds, 101 puts, 1,557 to 1,576 where
1,550 to 1,575 was written, and 5,153 to 5,197 where 5,150 to 5,195; a reply flush 11 fewer, 253 to 256, and the
large put 3 fewer, 122 to 139, as written. **What `6f85365` wrote as today's for those two was wrong:** it was
theirs before W27, whose record said W27 left them unmoved; W27's record is corrected above. **A reading taken
wrongly and caught:** a new case's first figures came from stale objects, a worktree of the earlier commit having
built into the same target directory after this tree's sources were last written; sources touched, it read
otherwise. **A case of its own, written after the change:** a key put 81 times in a write against 41, some five asks
a put more (187 to 198 for forty) where nine (347 to 362 against `6f85365`, failing). **Mutants, eight by hand, all
failing a case:** the key copied anew when done again (the new case); the tree's name copied anew for each, and a
new key copied twice (three and four count cases); a key done again said again, or taking the place of the first
thing done, and something else done leaving the keys done before it (the kernel's `replay` cases); a put bringing
nothing toward the bound, and the bound not held after a put (its `spill` cases). **In time: not read**; the reading
is the next run of the rows on CI.

**W30. What was under a key is copied out only for what reads it (2026-12-13, by the measurer).** Found reading
`change_with` for the put's share of a flush: its laid arm copied the row's value out of its cell (`laid.get`) for
every put and delete and gave it to a closure that, for those two, reads nothing; only an append reads what was
there. `change_with` is now told whether its closure reads, by a word a branch passes down. **Written before it**
(`e48328c`, four count cases failing in release and three with checks; counted by a plant read at each section's
ends at W28's head, the figures re-read there with sources touched): 202 asks fewer a commit of the every-leaf case,
its 200 puts and two of the catalog's; 4 a reply flush; 39 a flush that folds; 2 the large put; 40 for forty more
puts of one key. **Read, release:** 1,624 to 1,634, 249 to 252, 1,518 to 1,537 and 153 to 158, each as written. With
checks 23,735 to 23,771 and 5,111 to 5,155, one and three fewer than written. The large put 119 to 137 where 120 to
137 was written: its first round asks 3 fewer, which the plant showed and was written down as 2. **Mutants, five by
hand, all failing a case:** a put reading what was there, the copy made only when not read, and a branch passing
down that it reads (four count cases); an append given nothing (eleven of the kernel's `appends` cases); a branch
passing down that it does not read (one). **In time: not read.**

**W31. A tree the write has is kept under the name it had (2026-12-13, by the measurer).** Found by listing the size
of each ask of a put done again (a plant in `counted.rs`'s allocator, reversed): beside the value's own, one ask of
the tree's name's length. `changing`, the one way a tree is changed, takes the tree out of the write's trees and
puts it back, and put it back under a copy of its name. It is now taken out with the name it was kept under
(`remove_entry`) and put back under that. **Written before it** (`W30`'s head re-read, sources touched; three count
cases failing first in both builds): 199 asks fewer a commit of the every-leaf case, 98 a flush that folds, 1 a
reply flush, none the large put, 40 for forty more puts of a key. **Read:** 1,425 to 1,435 and 23,536 to 23,572 with
checks; 1,420 to 1,439 and 5,013 to 5,057; 119 to 137; 113 to 118: each as written. **Mutants, four by hand:** the
tree put back under a copy of its name fails four count cases; a tree taken away forgotten, a `replay` case; a
failed change losing the write's tree, `a_commit_the_system_refuses_is_made_again_and_nothing_is_lost`. **One
survived every case I had run:** a failed change to a tree not yet the write's making it the write's, a guard older
than this piece. I took it for one no case could see, a failed change having changed no row. The kernel's writer
gave the input that sees it: a refused change has read its leaf into memory on the way down, so a tree wrongly kept
is written again by the commit. `a_refused_change_leaves_its_tree_out_of_the_write` holds it: two databases made
alike, one refused an append in the write and one not, end at the same page; under the mutant, at page 12 where 10.
**In time: not read.**

**W38. A branch written again over the separators it was read with is its page, with its children written over
(2026-12-14, by the measurer).** From the profiles of the three rows with nothing synced on master at `dc948ec`:
`write_branches` is 11.1 parts in 100 of a reply appended to (20,153 samples), 8.1 of a reply as the app writes one
(1,650 of 20,264) and 10.5 of a step's samples in the door (995 of 9,466), and half of it is `branch_cuts`. A commit
that changes one leaf under a branch of a hundred children read every separator of the branch, weighed each for a cut,
cut it to what the page's prefix leaves of it and laid it again, to make the page it had read but for one entry's child.

**The piece.**

- **A branch keeps the page it was read from** (`Read::was`) while its entries are that page's, each in its
  place, and none of its separators goes on elsewhere. Whatever gives a branch in memory an entry or takes one
  lets go of the page: a range cut out of it, and a join, of the branch an entry is taken from and of the branch
  given another's entries.
- **Written again with the page still, under the fence it had, each entry come to one page, it is a copy of
  that page** with what each entry says of its child written over where it lies
  (`format::branch::write_over`), then stamped and summed. No separator is read, weighed or laid. The root is
  written so too where it has more than one entry, and is then not a root that may give way.
- **Any other branch is laid as before**: one with a leaf cut in two under it or a leaf come to nothing, one
  cut or joined, one with a separator that goes on elsewhere.
- **The file is the same file, byte for byte.** The page a writer lays for those separators is the page read
  but for the children, the stamp and the sum, and pages are placed in the order they were. A build with checks
  lays every such branch by the writer as well and holds the two equal.

**Written before it** (`f437fe0f`, three count cases failing, `crates/kernel/tests/over.rs`, by
`Db::entries_laid`): a commit that puts over one row in each of fifty leaves of a tree of twenty thousand rows
lays 0 entries of a branch, where it laid 550; a write that spills twice and commits 0, where 3,138; with one of
the fifty leaves cut in two, 2 to 130, where 553. Cycles against the build before it (master with W32 to W37): a
reply appended to 6 to 10 parts in 100 fewer, a reply as the app writes one 5 to 9, a step 5 to 9. Instructions:
7 to 12, 6 to 11, 6 to 10. The load: none within half a part.

**Read:** 0, 0 and 78 entries laid. What `counted.rs` reads is under W39, where its ranges were read again over all
three pieces.

**Read in cycles and instructions** (2026-12-14: two processes of each build, four sides loaded at once and
timed by turns; each of the four ways one process of the one can be set against one of the other is a figure):

| Row | Read of | Before, medians of the two | With W38 | Time shorter by, in 100 | Instructions fewer | Cycles fewer | Written before |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A step, nothing synced | 15,360 steps a side | 623.8 and 617.6 µs | 587.1 and 582.2 µs | 5.1 to 6.5 by pairs, give or take 0.3 | 6.2 to 6.5 | 3.7 to 5.1 | Instructions 6 to 10; cycles 5 to 9 |
| A reply as the app writes one | 50 replies a side | 422.74 and 429.30 ms | 403.76 and 404.00 ms | 4.5 to 5.9 | 6.3 to 6.4 | 3.5 to 5.0 | Instructions 6 to 11; cycles 5 to 9 |
| A reply appended to | 20 replies a side | 7.267 and 7.393 s | 6.917 and 6.947 s | 4.8 to 6.2 | 8.7 to 8.8 | 4.7 to 6.3 | Instructions 7 to 12; cycles 6 to 10 |
| The load | Once a side | 1,329 and 1,332 s | 1,317 and 1,318 s | Four loading at once | 1.5 to 1.6 | 0.8 to 1.0 | None within 0.5 |

- **Instructions are as written on all three rows. Cycles are under on all three, and the load missed.**
- **Why the cycles are under.** I wrote cycles as a share of instructions. What went ran faster than the rest
  does: by these readings 6.3 parts of the reply's instructions were some 4.3 of its cycles. It was a loop over
  the bytes of a page just read, all of it in the cache, with nothing asked of the allocator.
- **Why the load missed.** I wrote that the load lays its branches for the first time. Its commits are many, and
  each after the first passes through branches the commits before it wrote: those that gain no leaf are written
  over. A part and a half of its instructions went with them.

**Mutants.** Of the format's `write_over`, ten by hand, all failing a case (`80fe0687`). Of the kernel's side,
twenty by hand (`bea82dd0`): seventeen failed a case of the suites they were run against, and three lived
until a case was written for each or the list of suites was widened: the summary under a branch not folded (no
case was of a tree that keeps a summary: one is now, held to a tree made at once over six ranges); a root of one
entry written over (no commit writes one, so one is made by hand in `tree.rs`'s tests and held to give way); a
root that stood taken for one that may give way (three tests of `tree.rs` that the first list left out fail
it).

**Found on the way.** The first test at the write asked five things of the entries, three of them implied by
the others. Asking instead that the page is let go of where the entries change found the one place that was
missing: a branch given another's entries by a join kept its page, and two cases of `left.rs` refused a commit
of 72 entries over a page of 40. The format refuses more children than the page has entries, so nothing was
written wrong.

**W38b. What a commit stops using is found from the children its write read (2026-12-14, by the measurer).** From W38's
profile: with the branches written over, the pass that finds what a commit stops using (`Db::left`) still went into
every entry of every branch in memory, and asked after every child of every page read, to learn of nearly all of them
that the write still has the page.

**The piece.** A branch in memory that has still the page it was read from (W38), a page of a commit before, has
that page's entries: an entry the write did not read is the page the entry names, kept. So only the entries read
are gone into, and of that page only the children read are asked after. A page the write spilled is stamped with
the write's number and is in no tree of a commit before; a branch read from one is gone into at every entry. It is
told by the stamp of the page read and not by what the write says it spilled, which a spill the system refused has
already taken the page out of.

**Written before it** (`4a4ec757`, the count case failing, by `Db::asked_after`): a commit of fifty leaves under a
tree of twenty thousand rows asks after at most 110 pages, where 552. Cycles against W38: a step 1.5 to 3 parts in
100 fewer, a reply as the app writes one 2.5 to 4.5, a reply appended to 3 to 5.5; instructions 1.5 to 3.5, 2.5 to
5, 2.5 to 5; the load 0.5 to 2 fewer cycles.

**Read:** 60 pages asked after.

| Row | Instructions fewer, in 100 | Cycles fewer | Written before |
| --- | --- | --- | --- |
| A step, nothing synced | 4.1 to 5.4 | 0.6 to 3.6 | Instructions 1.5 to 3.5; cycles 1.5 to 3 |
| A reply as the app writes one | 4.7 to 5.1 | 2.1 to 4.0 | 2.5 to 5; 2.5 to 4.5 |
| A reply appended to | 7.0 to 7.2 | 1.9 to 6.0 | 2.5 to 5; 3 to 5.5 |
| The load | 0.1 to 0.4 | 0.4 to 1.5 | Cycles 0.5 to 2 |

(Two processes of each build, four sides loaded at once and timed by turns, 2026-12-14; the machine was busy, and
one process of the new build read its steps 12 parts longer by block than the other.)

- **Instructions are over what was written on all three rows; cycles are as written or under.** What went is mostly
  the halving search that asked of each child whether the write keeps it: many instructions and few cycles, the
  list being in the cache. I wrote the two as one figure.
- **The load's instructions miss**, at 0.1 to 0.4 parts fewer. The same build's load read 0.9 parts apart between
  this run and the next and 0.1 to 0.2 within one, so this is at the edge of what a run tells.

**Found building it.** The first form told a page of a commit before by the write's list of what it spilled. A spill
the system refuses takes its pages out of that list, and a branch read from one then stood over a page it had no
right to: a commit freed a page twice. `spills.rs` failed it; told by the stamp, it holds.

**Mutants.** W39 replaced the list this piece kept of what stands, and its mutants are under W39. Of the form
this piece had, eleven by hand of the condition and of what is asked after. With checks ten failed a case and one
lived: a page of the write's own read under a branch that stands, passed over as one the page names. The case meant
for it forged a stamp, and the store refused the forged page under the true code and the mutant alike. Made from a
real spill, the case fails it in both builds (with checks by the pass that finds everything both ways, without by
the page being free that the commit keeps). Without checks all eleven fail a case.

**W39. A branch a write passes through is its page (2026-12-14, by the measurer).** From the profiles of W38b's tree (a
reply as the app writes one, 7,688 samples; a reply appended to, 18,214) and of LMDB's beside it. LMDB's reply is its
writes: `pwrite` and `writev` are 53 parts in 100 of a reply as the app writes one and 54 of one appended to, and
everything else it does is under half its time. Hardwood's `pwrite` is 11 parts of its reply, about half the bytes LMDB
writes. So what hardwood is slower by is its own work in memory, and of that the largest thing a design could take away
was what it did with every entry of every branch a write went through: a branch of some hundred and fifty entries was
made a separator and a node an entry when it was read (`load_given`, 14.8 parts of the reply, a third of it the branch),
and its commit went over all of them to join what is small, to fence, to find what it stops using, and to write.

**The piece.** A branch a write goes through is held as the page it was read from and a node for each child the
write read under it (`Node::Over`, `tree/over.rs`; design.md, "A branch a write passes through is its page"). A
key's entry is found by halving over the page's separators where they lie. The commit goes over the children read.
Written again with each child come to one page, it is a copy of its page with those entries written over
(`format::branch::write_over_at`), and how many keys are under it is what its parent said, less what went and what
came. Where its entries change as a whole it is made entries in memory, as a leaf held as bytes is made rows.

**Written before it** (`08927433`, the count case failing,
`over::a_write_and_its_commit_go_over_the_entries_the_write_read_and_no_other`, by `Db::entries_gone_over`): a write
that puts over one row in each of fifty leaves of a tree of twenty thousand rows, and its commit, go over at most 400
entries of branches, about 320 with checks and 260 without, where 3,308 and 2,758. Cycles against W38b: a reply as the
app writes one 6 to 11 parts in 100 fewer, a reply appended to 6 to 11, a step 4 to 8; instructions 8 to 13 on the
replies and 5 to 9 on a step; the load 1 to 3 parts fewer cycles. The same file, byte for byte.

**Read:** 298 entries gone over with checks, 240 without. The small trace's file is the same page for page as
W38b's, but for the head.

**Read by `counted.rs`, and not written before.** As first built it asked the allocator some 200 times more a
commit of every leaf: a vector and a copy of a separator for each child written, in each pass of the commit. The
count case of that commit said so on the day, when master was merged in. With the children written into one vector,
each under its separator where it lies in the page:

| What | Before | With W39 |
| --- | --- | --- |
| A commit that writes every leaf, asks | 1,392 to 1,422 (master) | 1,391 to 1,401 |
| A reply flush, asks and bytes | 180 to 240; 280,000 to 345,000 | 162 to 186; 151,467 to 193,539 |
| A flush that folds, asks and bytes | 1,345 to 1,385; 660,000 to 720,000 | 1,347 to 1,356; 521,090 to 549,786 |
| A large put, bytes | 182,540 to 187,452 | 136,157 to 141,533 |
| Pages made rows: a flush, one that folds, a large put | 5, 7, 1 | 0, 0, 0 |

**Read in cycles and instructions** (2026-12-14, on a desk: two processes of each build, four sides loaded at once
and timed by turns; each of the four ways one process of the one can be set against one of the other is a figure):

| Row | Read of | W38b, medians of the two | With W39 | Time shorter by block, in 100 | Instructions fewer | Cycles fewer | Written before |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A step, nothing synced | 15,360 steps a side | 735.5 and 733.6 µs | 639.4 and 638.0 µs | 12.7 to 13.2 | 12.7 to 13.0 | 10.2 to 10.9 | Instructions 5 to 9; cycles 4 to 8 |
| A reply as the app writes one | 50 replies a side | 398.39 and 393.82 ms | 349.58 and 346.17 ms | 11.2 to 13.1 | 6.5 to 6.6 | 10.4 to 11.2 | Instructions 8 to 13; cycles 6 to 11 |
| A reply appended to | 20 replies a side | 6.825 and 6.835 s | 5.825 and 5.750 s | 14.7 to 15.9 | 8.7 to 8.8 | 14.3 to 15.1 | Instructions 8 to 13; cycles 6 to 11 |
| The load | Once a side | 1,741 and 1,775 s | 1,744 and 1,772 s | Four loading at once | 0.5 to 0.8 more | 0.4 more to 1.7 fewer | Cycles 1 to 3 fewer |

- **The step is over what was written, in instructions and in cycles.** I scaled the step from the profile of a
  reply, where the folds' leaves are most of what a commit writes. What I expect and have not checked, there
  being no profile of W38b's step: a step's commit writes a few leaves under as many branches, so the branches
  were a larger part of it than of a reply.
- **A reply's instructions are under and its cycles at the top or over.** What went with the entries was not
  mostly instructions: it was a separator copied into memory of its own for each entry, and the allocator asked
  for it. A flush asks for half the bytes it did. I wrote cycles as a share of instructions, as if what went ran
  as the rest does; W38 missed the other way for the same reason, what it took away being a loop over bytes in
  the cache.
- **The load missed: its instructions are 0.5 to 0.8 parts more, both processes of the new build over both of
  the old.** Not looked into. The same build's load read 0.9 parts apart between this run and the one before it
  and 0.1 to 0.2 within a run, so half a part within a run is a difference and not the run.
  What I expect and have not checked: the load cuts a leaf in two under its last branch at nearly every commit,
  the one case the page saves nothing in, the branch being written entry by entry after it was searched where it
  lies. A profile of the load would say.
- **The step's cycles in this run are not the step's cycles in the run before it**: W38b's two processes read
  42.8 and 42.9 G cycles for their steps here and 35.9 and 36.9 G there, over the same 95 G instructions. The
  machine was doing something else while the steps were read. The sides are read by turns, so each build had
  the same of it, and the replies' cycles are within 8 parts of the run before.

**Mutants, by hand, with checks.** Thirty-eight of the kernel's side and eight of the format's. The format's eight
all failed a case on the first run. Of the kernel's, thirteen lived the suites they were first run against, and
each was a finding:

- **The catalog** (one, and two more written for the fix): above.
- **A page of no entry held as its page.** No writer lays one, and a file made elsewhere could hold one: a key has
  no entry to be under in it. What may be held so is now what `Over::of` takes, with a case of a page of no entry
  and of one with a separator that goes on elsewhere.
- **A root of one entry held as its page, written over; and a root of two given way as if it had one** (two):
  no commit writes a root of one entry, so one is made by hand over a leaf and over a branch, and a root of two
  leaves is held to lay no entry.
- **A root of one entry not seen to entry by entry where fences are seen to** (one): no case could tell the guard
  from its absence, the root's one child holding its fence already and `write_tree` giving way either way. The
  guard is removed.
- **The interval of the entry beside a leaf that came to nothing** (two): no case deleted every row of a leaf by
  its keys under a branch of a tree with a branch in it. One does now, of the first leaf, one within and the last,
  under a root and under a branch.
- **A branch fenced anew left as it was** (one): the cases of fences are of a tree of keys of 1,200 bytes, whose
  separators go on elsewhere, so no branch of it is ever held as its page. The first case I wrote for it used
  that tree too and the mutant lived it. The case is now of a tree whose separators lie whole in their pages, and
  holds that the branch is its page before the commit.
- **The keys under children not read not counted** (one): no case asked for the row with a number of rows before it
  inside a write.
- **Scans inside a write** (four): stopping an entry early, going forward for backward, starting at the first
  entry, going on to the entry that begins at its end. No case scanned inside a write a tree with a branch in it.
  One does now: every pair of ends over seven points, both ways, against the keys there are, and what two scans
  read from the file with nothing kept, two pages each.

All thirty-seven that remain fail a case. Not run without checks.

**Found on the way.**

- **A branch made entries after it was read had named nothing to the commit.** Nothing is noted of a branch held
  as its page where it is read; made entries, joined, and its page let go of, its commit read the page again to
  learn what it named. `left.rs` failed it. What the page names is now noted where it is made entries, and where
  a spill writes it.
- **The catalog's branches did not stand.** A commit goes into its trees to find what stands, and not into the
  catalog, so the root of a catalog of two levels was read again. A mutant that dropped the catalog's kept pages
  lived, there being no case of such a catalog that went far enough to lose a tree. The catalog's branches now
  stand as a tree's do, and a case of eight hundred trees holds it.
- **A scan inside a write** went over every entry of a branch in memory, and would have made every entry of one
  held as its page. It goes to the entries its range covers.
- **A forged page this store laid, held as its page, stopped the process** (found by CI, run 49270182015, on the
  pull request's first run; my miss). A page this store laid is believed well formed with no pass over it (W26),
  so a branch rewritten beneath the store, to the checksum and the stamp laid, was made its page with no entry of
  it read, and the first key looked for under it met an entry outside the page where the code says no entry is
  refused. `a_laid_page_forged_to_its_checksum_and_stamp_is_read_without_a_panic` of `checks/tests/laid.rs` failed
  it in a build without checks, the only build in which that case writes, and I had run that suite with checks
  alone. `Over::of` now reads each entry once, where the branch is made its page, and takes none with an entry
  that is none: such a page is read entry by entry as before W39, and refused. It reads them where it asked each
  whether its separator goes on, which `Branch::any_goes_on` answered from one byte an entry; that is gone from
  the format. A case holds a page with an entry outside it, and one whose first or second entry names the file's
  first page, to be held so by nobody; seven mutants of the one line each fail it. **Not timed:** the builds
  timed above read one byte an entry there, and this reads each entry, once a branch a write.

**What is left, by the profiles of W39's build** (2026-12-14, on a desk; 44,920 samples of the step, 7,225 of a
reply as the app writes one, 19,553 of a reply appended to; parts in 100 of each, a function with all under it):

| What | A step | A reply as the app writes one | A reply appended to |
| --- | --- | --- | --- |
| The commit, all of it | 65.7 | 57.0 | 55.2 |
| `pwrite` | 20.3 | 10.1 | 11.4 |
| `Space::release_young` | 9.0 | 7.6 | 7.0 |
| A page read from the file (`Store::page`) | 9.5 | 8.4 | 7.4 |
| A get | 10.6 | 16.9 | 20.2 |
| A put | 16.2 | 15.6 | 23.1 |
| `load_given` | 6.9 | 6.8 | 4.4 |
| The search of a branch held as its page (`Over::under`) | 1.9 | 7.3 | 9.8 |
| `memcmp`, wherever | 2.3 | 6.4 | 9.1 |
| The allocator | 7.4 | 7.8 | 5.8 |

- **`release_young` and `wants_checkpoint` are before the runs piece** (#449, merged): the build profiled is cut
  from a master before it. They are to be read again on master.
- **The search of a branch where it lies is 7.3 parts of a reply as the app writes one and 9.8 of one appended
  to**: of the first, 525 samples, 277 its own and 195 `memcmp`. W39 took `load_given` from 14.8 and 13.8 parts
  of the two replies in W38b's build to 6.8 and 4.4, and this search is part of what it paid: in W38b's build it
  was over entries in memory and no function of its own. Each look reads the whole entry, child and summary with
  the separator, and orders the page's prefix against the key again. The next piece: the key is ordered against
  the prefix once a page, and a look reads the separator alone. The same holds of a leaf's cells
  (`cells::find`), on the read path too.
- **A page read from the file is 8 to 10 parts**: the copy out of the map and its sum. Not reading a page the
  store wrote is the owner's to decide (plan.md, W26's second part).

**What a commit's writes cost, and a trial not kept: a write out to the memory pages it lies in (2026-12-14, by
the measurer).** The calls that write a commit's pages (`put_out`) are 23, 21 and 13 parts in 100 of a step, a
reply as the app writes one and a reply appended to, by W46's profile. This is what they are made of.

**Where the calls go**, printed by one side after its load (`scratch/calls`, sixteen rows): a step's commit
writes some 55 pages, the app's reply some 20, a reply appended to some 200. None has a free extent that holds
it, so each is laid in the largest free extents, largest first, and written a call a run. The largest free
extent was 25 pages at the first row and 10 at the sixteenth: a step's commit went out in three or four runs,
a reply appended to in sixteen to twenty runs of 10 to 13 pages. What a commit stops using comes back
a page here and a page there, joined only where two lie together, so the runs shorten as a session goes on, and
the rows are timed some thousands of commits in. A commit's page of the chain is a call of its own unless a free
extent begins past the commit's last page.

**Counted where the rows are timed** (`ab-x416`, the door's side counting its calls that write the data file;
a commit is a record of the journal; `scratch/trial-calls-counted-16k`):

| | Calls a commit | Pages a commit | Pages a call | In the first tenth of the rows | In the last tenth |
| --- | --- | --- | --- | --- | --- |
| A step, 15,360 of them | 25.6 | 53.3 | 2.1 | 14.2 calls, 3.4 pages a call | 38.9 calls, 1.5 pages a call |
| A reply as the app writes one, 12,000, its folds among them | 79.1 | 128.1 | 1.6 | 72.1, 1.8 | 85.8, 1.5 |
| A reply appended to, 4,800, its folds among them | 653.0 | 2,305 | 3.5 | 272.7, 8.4 | 738.0, 3.1 |

Written before the count: a step 25 to 60 calls a commit, the app's reply 10 to 30, a reply appended to 60 to
200. A step is as written, at the low end. The two replies are three to eight times what I wrote: I wrote them
from the commits a reply's flushes make, some 20 and some 200 pages, and left out the folds, which are
thousands of pages each and are most of a reply row's pages. The calls a commit go up 2.7 times over a step's
rows and over a reply appended to's, as the free runs shorten.

**What a call costs here**, apart from the door (`pw2.c`, this Mac, APFS, a file of 1.2 GiB in the cache, 5,000
calls each; the system's pages are 16 KiB):

| Pages of 4 KiB a call | Onto pages clean in the cache, us a call | Onto the same pages again, dirty, us a call |
| --- | --- | --- |
| 1 | 16.0 | 3.4 |
| 4, anywhere | 31.7 | 4.5 |
| 4, one whole memory page | 4.2 | 3.8 |
| 14 | 30.5 | 8.4 |
| 55 | 50.1 | 24.5 |

Onto clean pages a write that covers a memory page only in part costs some 13 us for each end that does. Onto
dirty pages there is no such cost: 3.4 us a call and 0.45 us a page.

**The trial** (`scratch/trial-whole-memory-pages`, in `sys` alone, never to merge: it knows nothing of leases):
each write goes out to the bounds of the memory pages it lies in, what lies beside it copied from the map and
written again as it is. **Written before it was timed**, against W48, by the clock: a step 10 to 20 in 100
faster, the app's reply 10 to 20, a reply appended to 8 to 18. **Read** (`ab-xov`, three sides by turns: LMDB,
W48, the trial):

| | The clock, by whole blocks | Instructions | Cycles |
| --- | --- | --- | --- |
| A step | 4.8 slower | 4.6 more | 8.7 more |
| A reply as the app writes one | 9.8 slower | 5.4 more | 8.2 more |
| A reply appended to | 5.9 slower | 3.1 more | 4.3 more |

**It missed, the other way, on every row.** I took the pages a commit writes over for clean ones. Nothing in
these rows is ever synced, so every page the load or a commit before wrote is dirty in the cache still, and a
dirty page has no cost for being covered in part. Rounding out took nothing away and added up to six pages a
call, copied and written: some 250,000 instructions more a step, over the 26 calls a step's commit makes.
Where a database is synced the pages are clean and
the 13 us an end is paid, but there the sync is what a commit costs.

**What stands.** The rows' cost in `put_out` is calls, at 3.4 us each, and pages at 0.45 us. By those two
figures a step's 26 calls and 53 pages are 111 us, a quarter of the 445 us a step took in the run that counted
them, which is what the profile gives `put_out`; in one run they would be one call and 27 us. That is reckoned
from the count and the two figures, and no run has timed a step's pages in one call. How many calls is set by how long the free runs
are, and nothing a commit can choose among free pages keeps them long: where its pages go is already the fewest
extents that hold them. LMDB's page here is 16 KiB (its file's header says so), so it has fewer pages to
place for the same keys. Writing through a map makes no calls, which is most of what that trial's 8.0, 11.2
and 10.3 in 100 by the clock were. It is the owner's (the fifth principle).

**Beside LMDB, read three times more: a step is 1.4 to 1.75 by the run.** Four runs, each of three sides by
turns on this Mac, the door's side W46 or W48 (which the two that have both do not tell apart by more than
1.4 in 100):

| Door over LMDB | `ab-xzn`, W46 | `ab-xov`, W48 | `ab-xzo`, W46 | `ab-x416`, W48 |
| --- | --- | --- | --- | --- |
| A step, by medians; pair by pair; by whole blocks | 1.41; 1.41; 1.43 | 1.71; 1.72; 1.93 | 1.70; 1.75; 1.78 | 1.45; 1.43; 1.51 |
| A reply as the app writes one | 1.43; 1.66; 1.91 | by whole blocks 1.71 | 1.71; 1.89; 1.81 | 1.56; 1.73; 1.80 |
| A reply appended to | 1.69; 1.72; 1.74 | by whole blocks 1.76 | 1.67; 1.72; 1.78 | 1.65; 1.67; 1.64 |
| Instructions, the three rows | 1.87, 2.42, 2.20 | 1.95, 2.43, 2.23 | 1.98, 2.45, 2.23 | 1.89, 2.43, 2.20 |
| Cycles | 1.45, 1.76, 1.59 | 1.61, 1.73, 1.59 | 1.62, 1.78, 1.59 | 1.47, 1.76, 1.56 |
| The door's step, the median; LMDB's | | 671 us; 391 us | 590 us; 347 us | 445 us; 307 us |
| The door's load, by the clock | | 1,006 s | 1,164 s | 962 s |

The two replies agree across the four. **A step does not: 1.41 and 1.43 pair by pair in two runs, 1.72 and 1.75
in the two between.** Its instructions move with it, 1.87 and 1.89 against 1.95 and 1.98, which for one trace
and one build is the system's own work in the calls that write, since the door's is the same. Both stores are
slower in the slow runs, the door by more (445 to 671 us where LMDB 307 to 391), and the door's load is slower
in them too. I do not know what sets it: the machine was not mine alone in any of the four, the third side
differed in each, and three sides hold three files of 1.3 GiB in the cache. So W48's entry, which gives a step
at 1.41 and reckons 1.03 without what LMDB has no counterpart of, gives the low end: from 1.75 the same
reckoning is 1.28. A reading of this row to keep wants the machine to itself, which is the gate runner's.

**The door made with pages of 16 KiB** (`ab-x416`, its third side; LMDB's page on this machine is 16 KiB, and a
file takes pages of 4 to 64 KiB). Written before: I did not know which way; as a guess, a step within 10 in 100
either way and the replies 0 to 15 slower. Read against the door at 4 KiB:

| | The clock, pair by pair; by whole blocks | Instructions | Cycles | Calls a commit | 4 KiB of pages a commit |
| --- | --- | --- | --- | --- | --- |
| A step | 29 slower; 28 slower | 22.7 more | 20.5 more | 12.1 where 25.6 | 158.5 where 53.3 |
| A reply as the app writes one | 49 slower; 10 slower | 10.6 more | 7.7 more | 40.8 where 79.1 | 319.9 where 128.1 |
| A reply appended to | 17 slower; 16 slower | 12.4 more | 13.6 more | 624.3 where 653.0 | 5,356 where 2,305 |

Slower on every row, and a step by more than I guessed. A commit makes half the calls and writes three times
the bytes, a quarter fewer pages each four times as long, and every one is copied, summed and laid out whole.
Its load was 882 s where 962. Pages stay 4 KiB, as decided, and this is a reading beside that.

**Seen in the same runs and not a row of the table.** The side's load, the trace's file made in one write: LMDB
122 to 136 s, the door 962 to 1,164 s, at 12.4 times the instructions (8,970 G against 721 G in `ab-xov`). Two seconds of it sampled ten
minutes in: 45 parts in 100 are the hash of a long value, at the get that reads one and at the put that brings
one into the write (`Blake3::of`); 15 are the calls that write what the write spills. The hash is taken one
block at a time, 127 ns for 64 bytes and 27.7 us for a reply's 18,800, which is 648 MiB a second on this
machine. No row of the table times a load. The piece that would move it is the hash of a long value taken four
chunks at a time, as the hash is made to be; the rows' hashes are of a few blocks each (3.5 to 5.5 parts in 100
of a row) and would not gain by it.

**LMDB's own calls counted, and where the door's time is instead (2026-12-14, by the measurer).** W3a left a
reading to be taken before anything was decided of where a commit's pages lie: the calls that write pages a
commit, LMDB's beside the door's. "If LMDB pays what hardwood pays, the calls are not what stands between the
two." It pays more.

| A commit, over the timed rows | LMDB: calls | LMDB: 4 KiB of pages | The door: calls | The door: pages |
| --- | --- | --- | --- | --- |
| A step | 31.5 (18.1 in the first tenth, 36.5 in the last) | 136.1, which is 34 of its pages of 16 KiB | 25.6 | 53.3 |
| A reply as the app writes one | 77.4 | 333.8 | 79.1 | 128.1 |
| A reply appended to | 1,151.6 | 5,132.7 | 653.0 | 2,305 |

LMDB's are counted by a library put between it and the system's `pwrite` and `pwritev`
(`DYLD_INSERT_LIBRARIES`; run `ab-xx`, two LMDB sides, one counted), a commit being a write of its meta page.
The counting side read 0.997 of the other's time on a step, 0.997 and 1.005 on the replies: the count costs
nothing. Its pages lie 1.08 to a call on a step: what is free in its file is single pages too, as W3a said it
would be.

So the calls are not owed to the claim. Short-lived pages kept apart (W3a's first way) would be for the door's
own sake, and by the door's count would not show on these rows, where a step's commit is still in 26 calls
because the load left extents of some length. A map to write through is not what LMDB is ahead by: LMDB pays the
calls too, at two and a half times the bytes. Its trial read 8 to 11 in 100 of a row, which would be the door
ahead of LMDB on the calls, and it is the owner's.

**Where the door's time is.** A step is the door's 445 to 465 us against LMDB's 307. By the two figures
measured above the system's part of LMDB's step is about 168 us (31.5 calls and 136 pages) and of the door's
111 us: what is left is about 140 us of LMDB's own work and about 340 of the door's. W46's profile, read by
who asks and not by function:

| Parts in 100 of the row | A step | The app's reply | A reply appended to |
| --- | --- | --- | --- |
| The commit | 63.2 | 62.0 | 48.1 |
| Puts inside the write | 18.2 | 12.5 | 22.6 |
| Gets inside the write | 10.4 | 17.1 | 23.0 |
| Of the gets: whole pages read (`read::believed`, `Store::page`) | 5.9 | 8.6 | 10.2 |
| Of those: the copy out of the map; the sum; the room | 2.2; 1.6; 0.5 | 3.9; 2.2; 1.7 | 4.4; 2.5; 2.5 |
| Of the gets: the search of branches and of the leaf (`Over::under`, `Buffer::find`, `cells::past`) | 1.4 | 4.8 | 8.1 |

By function nothing is large but the calls that write: `pwrite` and `pwritev` 24.0, 20.2 and 11.3; the hash's
compression 5.5, 3.5, 3.9; copies 5.4, 5.9, 7.9; the page sum 4.9, 4.1, 4.9; the copy out of the map 3.6, 4.1,
4.5; the allocator about 8 on a step (before W48).

**A trial not kept: a write's tree reads a leaf by parts** (`scratch/trial-parts-in-a-write`, its first commit).
Only a reader whose slot holds its commit reads a leaf by parts (R13), and `by_parts.rs` holds the hold's own
tree to whole pages. A write holds the writer lock, so nothing it reads of the commit before it is given out
again while it reads. Written before: I did not know how many of a write's whole-page reads are of a leaf held
to its structure under its present checksum, guessed half, and wrote a step 1.5 to 4 in 100 faster, the app's
reply 2 to 5, a reply appended to 3 to 6.

| Against master, `ab-xop` | Pair by pair | By whole blocks | Instructions | Cycles |
| --- | --- | --- | --- | --- |
| A step | 0.9992 give or take 0.0036 | 1.5 slower | the same | 0.1 more |
| A reply as the app writes one | 1.0169 give or take 0.0052 | 0.8 faster | 0.2 more | the same |
| A reply appended to | 0.9878 give or take 0.0028 | 0.4 faster | 0.2 more | 1.0 fewer |

Nothing, where I wrote 1.5 to 6. Why: the trace's write gets a row and then puts it, so the leaf a get reads
next was written by a commit since it was last read. A page the store laid is held to its structure without a
walk (W26) and believed of nothing else until it is summed from the file, so its first read is whole, and a
write's gets are first reads. What a write's gets pay for whole pages is behind W26's second part.

**A trial of what is the owner's: a page the store laid believed as written** (the same branch's second commit,
never to merge; plan.md keeps W26's second part for the owner, and this puts a figure beside it). A page laid is
believed as its writer left it: not summed at its first read, held to its structure, and so read by parts by a
get, the trial before it still on. Written before: a step 3 to 6 in 100 faster, the app's reply 4 to 8, a reply
appended to 5 to 9; instructions 2 to 5 fewer.

| Against master, `ab-xoq` | Pair by pair | By whole blocks | Instructions | Cycles |
| --- | --- | --- | --- | --- |
| A step | 0.9854 give or take 0.0037 | 1.7 faster | 1.4 fewer | 1.2 fewer |
| A reply as the app writes one | 0.9774 give or take 0.0050 | 0.7 faster | 0.5 fewer | 0.7 fewer |
| A reply appended to | 0.9884 give or take 0.0035 | 0.5 faster | 1.0 fewer | 0.9 fewer |

A part or two in 100, where I wrote 3 to 9. It is about what the sum alone is of a write's gets (1.6, 2.2 and
2.5 parts), so the copy stayed: the leaves were still read whole. I do not know which of a read by parts'
conditions keeps them so, the leaf not being among those kept, not being the last read by parts, and its page
beginning as its parent says; the profile read by level under this build would say, and was not taken. As a
figure for the owner it is this: believing a page as written is worth 0.5 to 2 parts in 100 of each row, and
does not bring one to LMDB's.

**What stands, for the claim.** The calls are not owed, and nothing else in the profile is more than a few
parts. With nothing synced the door is at 1.4 to 1.75 of LMDB's on a step by the run, 1.65 to 1.9 on the app's
reply and 1.65 to 1.75 on a reply appended to. Two things that would take some of that off are the owner's and
stay so: pages written through the map, 8.0, 11.2 and 10.3 in 100 by its trial, and a page laid believed as
written, 1.5, 2.3 and 1.2 by the one above. Neither decides the claim. With both, reckoned by taking each
trial's share off a row's fastest run and as if the two did not overlap, a step is at 1.28 of LMDB's (from
1.41; 1.56 from 1.72), the app's reply at 1.44 (from 1.66) and a reply appended to at 1.48 (from 1.67).
`speed.step-and-reply` is withdrawn on that, by the owner (2026-12-14), and two claims are in its place: made
durable the rows are faster than LMDB's, and with nothing synced they take no more than two and a half times
LMDB's.

The owner refused both on 2026-12-15 ([not-building.md](not-building.md)), so the rows stand where they are read.

**Where two and a half is from.** It is my figure, not a reading's. The most any of the three rows has read on
master since W48 is 1.93, a reply as the app writes one by the program's own run (`deb90a4c`, loaded). A row
moves between runs with nothing changed by up to a quarter (a step, 1.41 to 1.75), for a reason not known. 1.93
and a quarter is 2.4. A bound of twice, which I wrote first, would pass or fail by the run.

**Corrected on 2026-12-15, the figure the same.** `deb90a4c` is from before W48, so its 1.93 was no reading since it.
What the bound stands on is the claim's own program, by medians, at one commit, on the runners its record is read on:
the four runs at `4658e11` that took a reading, whose most with its own movement on top is 2.29 (the claim's row,
above). Left out are the readings on this Mac, which are of other builds or taken by turns. From `deb90a4c` on they
reach lower by medians, a step at 1.33 there and the app's reply at 1.43 in `ab-xzn`, and none of their medians is
higher than the runners' most; by whole blocks, which the claim is not read by, a step reached 1.93 in `ab-xov`. The
runners' most of any row with the widest movement of any other is 2.56, past the bound, which is not left room for.

**Set down: BLAKE3's chunks four at once.** The side's load is 962 to 1,164 s against LMDB's 122 to 160, and 45
parts in 100 of it are the hash of long values. The function written over N words at a place
(`scratch/trial-chunks-four-at-a-time`, with its count case: 16 runs of the function for four whole chunks where
64, the blocks compressed as before) counts as written and is no faster: 6.8 us for 4,097 bytes, which go four
at once, where 4,096, which do not, take 6.3. It was set down before it was taken through the official vectors.
The compiler makes no vectors of it at four lanes or eight on this processor; at sixteen it does here (1,387 MiB
a second over a megabyte) and does not for x86-64, and at thirty-two it is slower than one block at a time. The
processor's own four-word vectors are to be had only through `unsafe`, which the workspace forbids outside
`crates/sys`: the safe forms need the caller to be marked for the feature, and a trait's function cannot be. So
the piece is the hash given to the kernel by the system, as the page sum is (W32), with its two forms held to
this one: the kernel's writer's and the design's to weigh, for the load and for a long value read, and nothing
for the three rows.

**W48. A write takes the rooms of the write before it (2026-12-14, by the measurer). Taken out on 2026-12-17: see
the end of this entry.** From the profiles of W46
and W47: filling a room asked for is 2.0 to 3.6 parts in 100 of the three rows by samples, giving rooms back 3.2
to 4.6, and the allocator's own slow path is under both. A write read each leaf it changed into room asked for
and gave it back when it ended; a commit laid each page it wrote out in room asked for and gave it back once
written. One room was kept (W37), that of a page pushed out, for the page read next. Now up to 4 MiB of each kind
are kept, 1,024 rooms of pages of 4 KiB, and are the next write's (`store::Rooms`). The bound is in bytes since
the review of #460: a count of rooms kept sixteen times as much of pages of 64 KiB, 128 MiB by a database doing
nothing.

| | Written | Read |
| --- | --- | --- |
| Rooms asked for by three writes of 500 leaves, one after another (1,030, 1,029 and 1,018 before) | 1,000 to 1,100, then under 40 each | 519, 16 and 7 |
| A reply flush's bytes asked of the allocator | not written | 40,107 to 74,291 where 81,771 to 139,899 |
| A step, by the clock, pair by pair | 0.8 to 2 faster | 0.3, give or take 0.3 |
| A reply as the app writes one | 0.8 to 2 | 0.9, give or take 0.4 |
| A reply appended to | 0.8 to 2 | 0.2, give or take 0.3 |
| Cycles, the three rows | within 1 of none | 0.1, 0.0 and 0.5 fewer |

The first write's count is half of what I wrote: the load's commit had laid out more than five hundred pages and
given their rooms back, and I had not counted it. Instructions are 0.6, 0.7 and 0.6 fewer.

The time is not what I wrote, twice. Before the piece, a trial of it (`scratch/trial-rooms-kept`, `abf1bf6e`)
was written at 2 to 4, 3 to 5 and 3 to 6 fewer cycles, from the samples under the fill and the giving back, and
read 0.4 fewer, 0.1 more and 0.6 fewer, with the clock 1.4, 1.2 and 1.6 faster. From that I wrote 0.8 to 2 by
the clock for the piece, and one row of three is there. Two things I had wrong. The samples under a fill are a
room's bytes being brought near, which whoever touches the room first pays, kept or asked for. And the trial's
other side was W47's code with its path turned off and not W46's with rooms alone, so what its clock read was
not the rooms' alone. The piece is kept for its count, which is one of the floor's, and it costs no row
anything; it is not a timing piece.

**Taken out (2026-12-17).** It cost no row anything, and I did not read what it cost in memory. elmdb's test of what
a full rebuild of its indexes may grow by allows 256 bytes an entity. Run against `ee89f428` it read 296 (run 49999414677),
and 75 in five runs at the commit elmdb has now, from before W48. The reviewer read every live byte counted from the process's
start, the most held while the rebuild ran, by a build of each (macOS, elmdb at `f5e388c1`):

| Entities | Before W48 (`24c5d3ce`) | With it (`ee89f428`) | No rooms kept, not even W37's | With it, over none |
| --- | --- | --- | --- | --- |
| 6,000 | 29,065,317 | 33,748,289 | 29,066,765 | 4,681,524 |
| 12,000 | 30,570,929 | 36,699,193 | 30,568,265 | 6,130,928 |
| 24,000 | 32,862,049 | 41,301,225 | 32,859,385 | 8,441,840 |

What it held was held still when the rebuild was done: 8,445,952 bytes at 24,000 entities, which is the 8 MiB it was
bounded by and the counts and the two lists beside them. It was as bounded as it said, and the bound was 8 MiB of a
database that does nothing, for 0.3, 0.9 and 0.2 in 100.

elmdb's test shows less than was there. It starts its profiler after it has filled the database, and the profiler
passes over what was asked for before it started: by it W48 held 0.32, 1.62 and 2.82 MB more, and keeping no room at
all read 20, 30 and 89 pages more than before W48, which the count from the start has within a page. One spare room
passes old pages on one after another, and none of them is counted. The reviewer and I each wrote that one spare room
would read within a page of before W48 by the profiler. It was read with a write's rooms given to it as well, and was
5, 10 and 57 pages lower, by the same passing on.

The code is what it was before W48 and not that variant: the last page pushed out, replaced or forgotten leaves its
room to the next page read (W37), and a write's rooms go back to the allocator. `counted.rs`,
`a_write_keeps_no_room_past_it`: three writes of five hundred leaves ask for 1,031, 1,030 and 1,030 rooms, and none is
held after any of them that was not before the first. The same count with W48 reads 502, 503 and 504 held. The ranges
W48 moved in `counted.rs` are what they were before it.

**Tried and not kept: what a search learned of a branch kept from write to write.** A write that reads a branch
reads every entry of the page once to hold it, and each search under it reads from the page the separators it
comes to, since the numbers a write before it made went with that write (W41); a reply flush reads about one
branch for each leaf it changes and looks in each a few times. The trial (`scratch/trial-numbers-kept`,
`1f2119b0`) kept what is known of a branch by page number with the page's sum and stamp, and gave it to the page
a branch is written over as. Written: 0.3 to 1, 1.5 to 3 and 2.5 to 4.5 fewer cycles, `Over::under` being 1.6,
5.3 and 9.1 by samples. Read: instructions 0.7, 1.1 and 1.7 fewer, cycles 2.7, 1.9 and 1.1 more, the clock 1.9
slower a step and 1.1 a reply appended to. What an earlier write learned is far from the processor when the next
wants it, and reading seven separators again from a page just copied and summed is cheaper than fetching what
was learned of them.

**What W47 and the two trials say together.** Within a write, work over bytes just touched is nearly free, and
nothing kept aside to spare it pays; a pass over a page removed moves its cost to the next pass unless it was
the last. What is left to gain in a write is therefore work done on bytes nothing else touches, or not doing a
whole act: a page not read, a page not written, a call not made.

**Beside LMDB at W46** (`ab-xzn`, 2026-12-14, three sides by turns on this Mac at a load of 5: LMDB, W46, and
the numbers trial), nothing synced:

| | The door's time of LMDB's: by medians, pair by pair, by whole blocks | Its instructions | Its cycles |
| --- | --- | --- | --- |
| A step | 1.41, 1.41, 1.43 | 1.87 | 1.45 |
| A reply as the app writes one | 1.43, 1.66, 1.91 | 2.42 | 1.76 |
| A reply appended to | 1.69, 1.72, 1.74 | 2.20 | 1.59 |

The app's reply has slow replies far slower than its median, so its three figures differ. The door retires more
instructions a cycle than LMDB does (2.6 to 2.9 against 1.9 to 2.2): it is bound by what it computes, and LMDB
by the bytes it moves, its pages being four times the size.

**What of the door's time LMDB has no counterpart of**, by samples in W46's profile, parts in 100 of a step, a
reply as the app writes one and a reply appended to:

| What | A step | The app's reply | Appended to | Why it is there |
| --- | --- | --- | --- | --- |
| A page read back from the file and summed, where the store itself wrote it (`Store::page`) | 9.4 | 9.5 | 10.7 | A page is believed only once it is summed from the file (W26). LMDB searches its pages where they lie in the map |
| The sum of each page written (the rest of `c6`) | 2.3 | 1.7 | 2.4 | Every page carries a checksum. LMDB's carry none |
| A row's hash, at each put and delete (`lift`) | 5.3 | 3.6 | 5.2 | Every tree keeps what its rows hash to, for a tree compared in one look |
| The commit's record (`append_commit`) | 4.8 | 2.7 | 2.3 | The record is what makes one sync enough, where LMDB makes two |
| What waits under a commit made free (`release_young`) | 5.1 | 3.1 | 1.0 | A page is free only once no reader can hold it, and what a commit says of the space is in the file |
| Together | 27 | 21 | 22 | |

Without them a step would be at about 1.03 of LMDB's, the app's reply at 1.1 to 1.5 and a reply appended to at
1.34. What is left over LMDB on the two replies is the tree's own work at pages of 4 KiB: half again as many
pages for the same keys, and for each leaf a reply changes a branch over it read, changed in one entry, summed
and written.

**Where each of the three rows stands, and what would move it.** None of this is the measurer's to decide:

- **A page the store wrote believed as written** (plan.md, W26's second part; the owner's). It is the first row
  of the table above. The trial read (`scratch/trial-kept-as-laid`): with 4,096 pages kept, 2.1 more, 1.5 fewer
  and 4.8 fewer cycles; with 256 kept, 1.2 more, 0.1 more and 0.1 more. So it pays only with more pages kept
  than the 256 a database keeps, and then on the replies. It gives up finding a write the system lost at the next
  read of the page, and finds it at the next checkpoint that verifies.
- **Pages written through a map** (design.md's fifth principle, "no writable map"; the owner's). The calls that
  write are 24, 20 and 11 parts of the three rows. The trial read (`scratch/trial-written-through-the-map`)
  10.9, 13.3 and 10.3 fewer cycles and 8.0, 11.2 and 10.3 faster by the clock: the largest single thing
  measured. It gives up
  the file being out of reach of a stray write in the process, and a full disk becomes a fault where it is a
  refusal. LMDB as elmdb opens it writes by the same calls the door does, so this would be the door ahead of it
  on the calls and not level with it.
- **A page larger than 4 KiB** (plan.md, Open questions) is decided: pages stay 4 KiB.

**W46. While nothing is leased, what a commit says is free is what is free (2026-12-14, by the measurer).** From
the profile of W41 and W42: making free what waits under a commit is 7.4 parts in 100 of a step by samples, 3.8
of a reply as the app writes one and 2.0 of a reply appended to, and taking the runs a commit writes in is 1.9 of
a step. The space kept the free extents in three ordered maps of some 44,000 entries each at the full shape: by
where they are, by how long, and as a commit says them (`told`), which is what is free and what is held out for a
lease, joined. With no lease nothing is held out, and the third was the first, extent for extent, kept and
looked at beside it at every give and take.

**The piece.** `told` is kept only while something is leased. It is made of what is free when a lease begins,
let go when the last ends, and made again where a write gone back from had ended one. While it is not kept, a
give says of what it joined what the join found, and a take of the extent it took from; what reads what a
commit says reads what is free. The check the space makes of itself now holds `told`, where it is kept, to what
is free and what is held out, joined, and to nothing where it is not. With it, in the same file: what undoes a
write's changes of the space is kept in room the space has from the write before, up to 4,096 changes, and a
change is forty bytes where it was 104 (what was said, four ordered sets, is kept elsewhere).

**Counted.** `space.rs`, `what_a_commit_says_is_free_is_not_looked_at_apart_from_what_is_free`: a give looks at
2 extents where 4, a take at 1 where 2, the largest taken at 2 where 3; with a lease that holds nothing out, the
same (as first written they were as they had been while anything was leased; see the review, below).
`counted.rs`, `what_undoes_a_write_s_changes_of_the_space_is_kept_in_room_the_space_has`: a mark of eight hundred
changes asked for 106,496 bytes at once, every mark; after the first it asks for under 1,024, kept or gone back
from, and the mark after one of more than 4,096 changes asks again. A reply flush asks for three or four
fewer rooms and some 6,000 fewer bytes, read and not written before, and the ranges its count cases hold it to
are restated.

**Written before it was timed** (`f4c4d968`), against W45, cycles fewer in 100, and read (four sides by turns:
W43, W45, this, and a trial over W45; `ab-vyzk`, the machine at a load of 6 to 7 of 10 cores):

| | Written | Read, cycles | Read, instructions | Read, the clock |
| --- | --- | --- | --- | --- |
| A step | 2 to 4 | 1.9 | 1.3 | 1.4 faster by whole rounds; 0.3 pair by pair, give or take 0.4 |
| A reply as the app writes one | 0.7 to 1.5 | 1.2 | 1.2 | 2.9 faster pair by pair, give or take 0.5 |
| A reply appended to | 0.3 to 1 | -1.1 | 1.0 | 3.1 slower pair by pair; 1.2 by whole replies |

The load ran 1.1 fewer instructions and 1.5 fewer cycles. The app's reply is as written. A step is a hair under:
I took `told` for four in ten of what a give does to the three maps, by counting lookups and changes, and it is
1.3 in 100 of a step's instructions and 1.9 of its cycles. I counted a lookup or a change of one map as
alike to one of another, and have not counted which map's the misses are. A reply appended to reads 1.1 more cycles on 1.0 fewer instructions. Two sides of one code differ on that row by 0.4
and 1.2 in the two runs of this day, so it is not told from nothing, and nothing of what it runs was made
longer.

**Mutants by hand, with checks**, thirty-two: of when `told` is kept and what reads it; of what a give and each
take say with no lease; of the three places it is made, let go and made again; of the room kept. Thirty failed a
case as the cases were first written, six of them the count case alone. Run again with that case left out, five
of the six fail the cases that hold the space to its pages and a database to its accounts; the sixth, `told`
kept with no lease, is the kernel as it was, and only a count tells it. Two lived:

- *A take of no pages says the extent it is of is cut*: it says the extent is no longer one and then that it
  is, which is no change. The guard was a line no case could tell from its absence, and is gone.
- *Room for any number of changes is kept*: no case had a write longer than the bound. The count case now has
  one, and the mark after it asks for room again.

**After its review (#459): no map of what a commit says is kept, leased or not.** The piece as first written
made `told` of every free extent when a lease began, and the review found it: a value too long for a cell is
staged under a lease of its own, so each such value walked what is free. Counted, a hundred leases of two free
pages begun, claimed and ended over 44,000 free extents looked at 13,185,250 extents. Master looked at 8.8
million of them: holding out again what is leased walked every free extent for each lease, at a lease's
beginning and at every claim, and the piece had added a copy to that.

What a commit says is free is the pages free or held out, in runs. No map of it is kept now. A run is found
from an extent of either kind, through the few held out against it and what is free against those
(`Space::said_of`): a give says the run it joined, a take and a claim the run they cut, and `is_told`,
`told_before` and `told_from` read what is free and then what is held out beside the place. With nothing held
out a free extent is a run and nothing more is looked at, so the rows' counts are the ones above. And what is
free under a lease is found by where it lies. Written before (`295f7f50`): under 1,500 extents for the hundred
leases. Read: under 1,500. One count of the kernel's own moved: where a followed commit says a page held out
stopped being free, six looks where three, the one held out and the free extent on either side of it.

A take of no pages says nothing. Beside something held out it would have said one run in two, and the guard the
first round took out as a line no case could tell from its absence has a case now.

Mutants by hand of this, with checks, thirty-three: of how a run is found, each way it goes on and each kind it
goes on through; of what a give, a take and a claim say; of what is held out under a lease and what is not; of
each reader of what a commit says, before a page and from it. Thirty-one failed a case as first written. Two
lived: the take of no pages, whose case had no free extent against what was held out and now has; and a line
that put what is held out under a lease in the order it lies in, which nothing reads it by, and which is gone.

**W47, tried and not kept: a leaf written from where it lies, under a header beside it.** A commit copies each
leaf it writes, the page whole into room asked for, to write sixteen bytes of header into the copy. By the profile
of this piece's build that copy and its room were 2.4 and about 1.5 parts in 100 of a reply appended to. W47 made
the header beside the page and gave the file the page as two parts, the header and the rest as it lies, by the
call W43 made. Written before (`dfc0545b`): the commit of five hundred leaves asks 5,590 to 5,612 times for
3,270,000 to 3,330,000 bytes where 6,104 for 5,348,065; and cycles fewer in 100, a step 1 to 1.8, a reply as the
app writes one 1.8 to 3, a reply appended to 3 to 4.5.

| | Written | Read, cycles | Read, instructions |
| --- | --- | --- | --- |
| The count | 5,590 to 5,612 asks, 3.27 to 3.33 MB | 5,604 asks, 3,319,745 bytes | |
| A step | 1 to 1.8 | 0.4 more | 0.5 fewer |
| A reply as the app writes one | 1.8 to 3 | the same | 0.6 fewer |
| A reply appended to | 3 to 4.5 | 0.1 more | 0.9 fewer |

The count is as written and the time is not there. A profile of W47's build beside this one's says where it went,
of a reply appended to, in 100 of the door's time: the build 16.0 then 13.7, so the copy and its room are gone;
the page's sum 4.9 then 6.9; the system's write of the runs 9.8 then 11.4. The copy was where a leaf's bytes were
brought near the processor at commit, some two microseconds a page, and the sum, taken next over the copy, found
them there. With no copy the sum brings them. And a page given to the system as two parts costs it more than as
one: of a step and of the app's reply, where most pages are written alone, a leaf alone went by `pwritev` with two
parts where it went by `pwrite`, and the two calls together are 24.0 then 23.8 and 20.2 then 22.7.

What I had wrong: I read the samples under the copy as the copy's cost. What a commit owes for a leaf is to read
its bytes once for the sum and to hand them to the system once, and whichever comes first pays for bringing them.
The copy came first. `build.rs`, `laid.rs`, `store.rs` and the format are as they were; the branch is
`kernel/leaf-where-it-lies`, not opened. What the two profiles agree on is the room: filling a room asked for
(2.3 to 3.3), giving rooms back (3.4), and the allocator's slow path, all of page-sized rooms asked for and let
go every flush. That is the next trial.

**W45 read again in the same run**, against W43: 1.0, 2.6 and 0.4 fewer cycles for a step, the app's reply and a
reply appended to (0.9, 2.4 and 1.2 the first time), on 0.4, 3.5 and -0.2 fewer instructions. The reply it is
for holds. A step reads one in a hundred fewer both times, which I did not write and have not found the reason
for; a reply appended to is within what two sides differ by.

**The trial of a page believed as written, with 256 pages kept where 4,096** (`scratch/trial-kept-as-laid`,
written before in its commit: a step no slower than W45, a reply appended to keeping 3 to 5 of its 4.8).
Read against W45: a step 1.2 more cycles on 1.2 fewer instructions, the app's reply 0.1 more, a reply appended
to 0.1 more. Both missed. A step's loss halves and does not go: it is not the pool alone, and I have not
counted what the rest is. A reply's gain goes altogether: a reply flush lays more pages than 256, so what it
reads back at the next flush was already pushed out. What the trial is worth to a reply is what it keeps of a
whole flush, and to a step it is so far a loss.

**The door's profile beside LMDB's, of the two replies** (W41 and W42, by samples; LMDB as elmdb opens it, pages
of 16 KiB):

| Of a flush of a reply appended to | The door | LMDB |
| --- | --- | --- |
| The time, at the gate's reading | 18.2 ms | 11.3 ms |
| In the system's write | 12 in 100 (2.2 ms) | 54 in 100 (6.1 ms) |
| Gets | 21 (3.8 ms), 45 in 100 of it reading a page back and summing it | 24 (2.7 ms) |
| Puts | 25 (4.6 ms) | 17 (1.9 ms) |
| The commit, but the write | 41 (7.4 ms) | about 1 (0.15 ms) |

The door asks less of the system than LMDB does, a third of it, at pages a quarter the size. What it is behind
by is work in the process, and most of that is the commit: a leaf a write changed is copied into memory, laid
again as a page, summed and written, and read back and summed by the next write, where LMDB changes its copy of
the page and writes it. A get apart from reading a page back is faster than LMDB's.

**W45. A scan inside a write walks a leaf the write has changed where it lies (2026-12-14, by the measurer).** From
the profile of W41 and W42: a reply as the app writes one scans inside its write at every flush, a few rows of a
tree it has just put rows into, and 2.8 parts in 100 of that reply by samples were under turning a changed leaf
into rows and dropping them. A leaf a write changes is held as its page's bytes (W20), and a scan of one made
every row of it a key and a value in room asked for, to give the few its range has. A step and a reply appended
to make no scan inside a write.

**The piece.** A scan searches the leaf for each end of its range, as a get does for its key, and gives each row
between from its cell: the key put together in room the tree keeps from scan to scan, the value as it lies in the
cell, or as the write holds it beside the leaf, or read from where it was spilled. The leaf's prefix is ordered
against each end once and counted as a page's is.

**Counted** (`counted.rs`, `a_scan_of_a_leaf_a_write_has_changed_asks_for_no_row_of_it`: a row put into each of
eighty leaves of a tree of twenty thousand rows, then eighty scans of three rows, forward and backward, inside the
write). Before: 6,256 asks and 759,840 bytes. I wrote one ask or none and under 4,096 bytes; it is 82 asks and 670
bytes. The bytes are as written and the asks are not, and I had not read what a read inside a write does before a
scan begins: it copies the tree it reads (`Db::fetch`), and a tree's root keeps which pages it has read in a
vector, eight bytes asked for a read. That is eighty of the 82, and the key's room asked for and grown once is
the other two. A read inside a write that copies no tree is a piece of its own, and a get pays the same.

**Written before it was timed** (`a6850942`), cycles fewer in 100, and read (four sides by turns: W43, this, and
the two trials below over this; `ab-vykm`, the machine at a load of 25 of 10 cores from work that was not this):

| | Written | Read, cycles | Read, instructions | Read, the clock pair by pair |
| --- | --- | --- | --- | --- |
| A reply as the app writes one | 1.5 to 3 | 2.4 | 3.6 | 5.2 faster, give or take 0.5; 2.4 by whole replies |
| A step | -0.2 to 0.2 | 0.9 | 0.2 | 0.9, give or take 0.3; 0.2 slower by whole rounds |
| A reply appended to | -0.2 to 0.2 | 1.2 | 0.0 | 3.0, give or take 0.6 |

The reply it is for is as written. A step and a reply appended to run the instructions they ran and read 0.9 and
1.2 fewer cycles, outside what I wrote: nothing of theirs changed, so that is what two sides of the same code
differ by in this run, and under some 1.5 in 100 of cycles tells nothing in it. I wrote give or take 0.2 from the
runs before, which were at a load of 6 to 9.

**Mutants by hand, with checks**, twenty-one: sixteen of the walk of a leaf's cells (each end of a range, taken in
and left out; the way it goes; a key's prefix, the bytes it shares with the key before and the rest of a long
key; a value in its cell, held beside the leaf, held as bytes; a walk told to stop, in a buffer and between two)
and five of the scan above it. Nineteen failed a case as the cases were first written. Two lived, and each fails
a case written for it:

- *A value held that is not bytes is given as no bytes*: no case scanned, inside a write, a value the write had
  appended to and not yet laid. `appends.rs` now scans the tree inside the write after each such append.
- *The prefixes a walk orders its ends against are not counted*: the count of prefixes ordered held no scan inside
  a write. `sought.rs` now holds twenty scans of a row a write put to six each: the leaf's and two branches',
  twice.

**Two trials read beside it, of two things the owner has not decided. Neither is built toward.** Each is a
scratch branch over W45 that is not for merge, with what I wrote before it was timed in its commit.

| Cycles fewer in 100 than W45 | A step | A reply as the app writes one | A reply appended to |
| --- | --- | --- | --- |
| A page a commit lays is believed as written. Written (`scratch/trial-kept-as-laid`) | 3 to 7 | 2 to 6 | 3 to 7 |
| Read | -2.1 | 1.5 | 4.8 |
| Instructions | 1.7 | 2.3 | 4.1 |
| Pages are written through the map. Written (`scratch/trial-written-through-the-map`) | 8 to 20 | 4 to 10 | 3 to 9 |
| Read | 10.9 | 13.3 | 10.3 |
| Instructions | 11.4 | 14.5 | 9.6 |
| The clock, whole rounds and replies | 8.0 faster | 11.2 | 10.3 |

- *A page a commit lays is believed as written* is the second part of W26 (`plan.md`): the store keeps each page
  a commit lays, the room it was laid in and no copy, and a read of it by the commits after takes that room in
  place of reading the page from the file and summing it. The first trial of it copied each page into what was
  kept and read 2.8 to 3.5 slower. This one copies nothing and keeps the last 4,096 pages laid. A reply appended
  to is as written. A reply as the app writes one is under, and a step is slower on fewer instructions, which I
  did not write and have not counted: what I take it for is that a step lays 51 pages a commit and each is now
  room newly asked for, sixteen megabytes of them kept, where it was one room used again. A pool of a few
  hundred is the trial that would say, and is not run.
- *Pages are written through the map* sets the fifth principle aside (`design.md`, no writable map): the map the
  store reads through is made writable, and a page inside the length the file has is copied into it where it was
  given to the system's write. It is the system's write that is saved, which was 24.0, 12.7 and 11.9 parts in 100
  of the three by samples. A reply read more than I wrote, and ran 14.5 and 9.6 in 100 fewer instructions: the
  write is more of a reply by instructions than by samples, which I wrote from, and I have not counted why. What
  it gives up is what the principle is for: a stray write through any pointer in the process can
  then change the file, and a write to a full disk is a fault and not a refusal. LMDB as elmdb opens it writes
  by the system's call as well, so this is not what LMDB has that the door has not.

**W43. A run of pages is written from where its pages lie (2026-12-14, by the measurer).** From the profiles of
W41 and W42: writing a commit's pages out is 25.0 parts in 100 of a step, 16.3 of a reply as the app writes one
and 15.7 of a reply appended to, by samples, and of that the system's own write is 24.0, 12.7 and 11.9. The rest
was a copy: for each run of pages placed one after another, a commit asked for room as long as the run, copied
every page of the run into it and wrote that. It was a third copy of each page in memory, 2.0 and 2.1 parts of
the two replies under the copy alone, and an ask as long as the run, two megabytes for five hundred leaves.

**The piece.** `File::write_parts` writes parts one after another at a place, each from where it lies. The real
system's is `pwritev`, sixty-four parts a call; a call that did not write all it was given is made good part by
part, each at its own place, and how many calls were made good is said, which is none where nothing went wrong.
A file with no such call writes the parts joined, as every file did, and a file lent is asked by the file's own
call. Windows' file is one with no such call yet: a run is joined there as it was, the count cases say so of it
(`WRITES_PARTS`), and the first run of this piece on Windows failed four of them for my having stated them of
every system. `Store::write_run` is `Store::write_pages` of pages that lie apart: each a page, each forgotten before the
write, the file made to hold them. A commit gathers which pages a run has, in room asked for once a commit, and
a page alone is written as before. The same file, byte for byte.

**Counted** (`counted.rs`, `a_run_of_pages_is_written_from_where_they_lie`: five hundred leaves of a tree, a row
of each put over in one write, 512 pages in one run at the end of the file). One call for the run and one for the
journal's record, before and after. The most asked for at once was the run's 2,097,152 bytes, and is under a
quarter of that; a build without checks asked for 7,438,817 bytes in all and asks for 5,300,000 to 5,360,000.
The bytes other cases count fell with it and their ranges are restated: a large value put whole, and each kind
of reply flush.

**Written before it was timed** (`eb4ecc03`), against W42 with its compare inlined, cycles fewer in 100, and read
(four sides by turns, each a process: W42, W42 inlined, this, and W44 over it; `ab-suvw`):

| | Written | Read, cycles | Read, instructions | Read, the clock pair by pair |
| --- | --- | --- | --- | --- |
| A reply appended to | 1.5 to 3 | 1.1 | 0.9 | 1.1 faster, give or take 0.4 |
| A reply as the app writes one | 1 to 2.5 | 0.1 | 0.4 | 0.2, give or take 0.5 |
| A step | 0.2 to 1 | 0.5 | 0.5 | 0.65, give or take 0.3 |

The step is as written and the replies are under. I wrote the replies from the samples under the copy, and most
of what those samples were is not saved: the copy read each page for the first time since it was laid, and the
misses of that reading are now the system's, which copies each page from where it lies where it copied the
joined run just written. What is saved is the writing of the copy and the asking for its room, which is what the
instructions say. The load ran 1.8 parts fewer cycles, one process a side and other work beside it, which tells
nothing.

**Mutants by hand, with checks**, twenty-four: of the gathering of a run in `put_out`, of `Store::write_run`, of
the real system's gathered write and the handle's, and of the file trait's two. Nineteen failed a case as the
cases were first written. Four lived, and each fails a case written for it:

- *A call is given one part* (`pwritev` of the first part only): the call says it wrote less than it was given,
  every part is made good one by one, and the file is right. `write_parts_at` now says how many calls it made
  good, and the case holds a run that goes well to none.
- *A page a run is written over is still believed*: no case read a page back wrong after a run. A page believed,
  written over by a run from where it lies and then written wrong under its header is summed again, the first
  page of the run and the last, and after a run the system refused (`store.rs`). The mutant that forgets only
  the first page of a run was first run after this case, and fails it.
- *The file is not made to hold a run*: no case failed. Four cases of `tree::load` never ended, their own loops
  trying a refused write again for ever, which is not a case telling it. A run written past the end of the file
  grows the file by a chunk, once (`store.rs`).
- *A file lent joins the parts*: the answer is the same and only the copy differs. A store over a file lent
  writes a run by the file's own call for parts (`store.rs`).

**W44, tried and not kept: what waits under a commit made free in the order it lies in the file.** Making what
waits under a commit free is 7.4 parts in 100 of a step by samples, nearly all of it giving each extent back to
the two ordered maps of what is free. I wrote (`96bfe921`) that giving them back in the order they lie, where
they came in the order the commit stopped using them, would run a step in 1 to 2.5 parts fewer cycles, a reply
as the app writes one in 0.5 to 1.5 and a reply appended to in 0.3 to 1, from nearer misses in the maps. Read,
beside W43 in the same run: 0.5 fewer, 0.4 more and 0.9 more; by the clock 0.2 a step, give or take 0.3. It is
not told from nothing. I had counted nothing before writing it: not how far out of order the extents come, nor
what of a give is misses. And it moved one case's asks by one (a reply flush with checkpoints behind it, 191
where at most 190). `space.rs` is as it was.

**The gate's rows read again on this machine** (`hardwood-measure --loaded speed-step-and-reply`, W41 and W42
over master at `deb90a4c`, one reading, at a load of 6 to 9 of 10 cores; no record is written, the claim not
holding): with nothing synced a step is 401.2 µs against LMDB's 301.0, 1.33 of it where it was 1.92 at
`dc948ec`; a reply as the app writes one 283 ms against 147, 1.93 where 2.84; a reply appended to 4.38 s against
2.70, 1.62 where 2.80. Made durable they are 0.60, 0.55 and 0.46. The data file is 1,351,352,320 bytes against
LMDB's 1,387,528,192, and 720 steps do not grow it.

**W42. Four pieces of a few lines, from the profile of W41: runs of one length ordered with nothing called, a
separator read alone by a commit and by a fence, and a put's tree taken from under its name where it is
(2026-12-14, by the measurer; one pull request, each piece with its own check).**

- **Two runs of bytes of one length are ordered eight at a time** (`cells::order_alike`): as numbers, the first
  two that differ deciding, with nothing called for the first thirty-two bytes and the library's compare past
  them. It is what sets a key against a page's prefix (`cells::past`), a cell against what is left of a key
  (`cells::order_past`), a key against what a branch's separators share (`Over::under`) and a fence against its
  page (`Over::fenced_by`). Held to the order of the bytes over every pair of runs of up to four bytes of three
  values and, in runs of every length up to forty-four, every place one byte can differ, by one and by the most
  a byte can: 13,000 orderings and more.
- **What a commit reads of a branch held as its page is the separator alone** (`Over::separators_read`,
  `Over::separator_read`, by `Branch::key`): each read the child's whole entry, what it says of its child and its
  summary, to get at its separator, 3.3 parts in 100 of a reply appended to by samples.
- **A branch is held to its fence with nothing called** (`Over::fenced_by`): the first separator read alone, and
  the page's prefix and it each against as much of the fence, 1.1 parts by samples.
- **A put takes its tree from under its name and puts it back there** (`Db::changing`): it removed the name from
  the write's ordered map and inserted it again, an act. The name stays where it is.

**Written before they were timed** (`e907b708` and `c9fe38a4`), the four together against W41 beneath them,
cycles fewer in 100, and read (four sides by turns, each a process, 240 steps a round and 64 rounds, 50 and 20
replies of 240 flushes; a minus is more):

| | Written | Read |
| --- | --- | --- |
| Cycles, a reply appended to | 4 to 8 | 1.9 |
| Cycles, a reply as the app writes one | 2.5 to 5 | 1.2 |
| Cycles, a step | 0.8 to 2.5 | 0.6 |
| Instructions, the replies | 1 to 4 | 0.2 and 0.5 |
| Instructions, a step | 0 to 2 | 0.4 |

**All three missed, and why.** `cells::order_alike` was a call: 677 samples of 13,983 in the profile of a reply
appended to over these four pieces, 4.8 parts in 100, in a function of its own, called once a look. I wrote
"nothing called" of what it does and did not read whether the compiler put it where it is used; it is W40's first
miss again, and I had not looked. What a commit reads of a branch came to 2.0 parts where it was 3.3 and I wrote
under 1.5, and holding a branch to its fence to under 0.4.

**The compare put where each look is** (`#[inline(always)]`, `c8058f0d`, with the reading above and what is
written of it): the function is gone from the binary. Written against the four pieces without it, cycles fewer in
100, and read by a second run of four sides by turns (`ab-suvw`):

| | Written | Read |
| --- | --- | --- |
| Cycles, a reply appended to | 1 to 2.5 | 1.3 |
| Cycles, a reply as the app writes one | 0.5 to 1.5 | 0.9 |
| Cycles, a step | 0 to 0.5 | 0.0 |
| Instructions, a reply appended to | 0.5 to 2 | 0.7 |

Each as written. By the clock, pair by pair: a reply appended to 1.5 parts in 100 faster, give or take 0.4; one as
the app writes it 0.7, give or take 0.5; a step 0.3, give or take 0.3. So the four pieces with it, against W41:
some 3.2 parts in 100 of a reply appended to, 2.1 of one as the app writes it and 0.6 of a step, each still under
what was first written of them.

**Mutants by hand, with checks.** Nine of `order_alike`: eight failed a case on the first run. The one that lived
compares the first eight bytes again where the second eight would be: every pair alike in the first eight then
falls through four rounds to the library's compare of what is left, which is the whole of it, so the answer is
the same and only the time differs; nothing but a clock tells it from the piece. Ten of the three others: seven
failed on the first run, and the three of `fenced_by` lived, no case asking a fence of another length, a fence
alike in length and not in bytes, or the prefix alone. A case of `tree.rs` now holds a branch held as its page to
the fence its page has and to no other, over pages with no prefix, a short one and one of more than eight bytes,
and first separators of 0, 1, 6 and 43 bytes: the three fail it.

**What a commit reads back and writes, counted at the full shape (2026-12-14, by the measurer; two throwaway
builds over W41's second form, one process each, 480 flushes of each reply and 6,400 steps after the load).**
The question W40's profile left: of the pages read out of the file inside a write, how many the commit before
wrote. A page is counted where `Store::page` copies it, by how many commits lie between the newest and the one
whose stamp the page carries.

| A commit, the mean | A step | A reply flush as the app writes one | A reply flush appended to |
| --- | --- | --- | --- |
| Acts | 132 | 384 | 7,119 |
| Leaves and branches copied out of the file | 24.9 and 22.5 | 65.6 and 46.9 | 1,269.8 and 1,065.3 |
| of which written by the commit before | 11.0 and 13.0 | 9.3 and 9.1 | 1,239.8 and 1,054.1 |
| written by the sixty-four before that | 9.7 and 9.5 | 49.8 and 35.2 | 19.6 and 7.4 |
| written longer ago | 4.3 and 0.0 | 6.6 and 2.6 | 10.5 and 3.8 |
| Leaves and branches found kept | 46.4 and 31.5 | 99.7 and 70.0 | 1,286.9 and 1,080.8 |
| Leaves, branches and other pages written | 26.4, 22.6 and 2.1 | 71.4, 49.5 and 4.2 | 1,273.7, 1,065.7 and 16.1 |
| Calls that write them | 17.7 | 16.7 | 358.1 |
| Extents and pages given back | 34.9 and 50.0 | 52.8 and 142.3 | 397.6 and 2,348.9 |
| Free extents and free pages as it gives back | 43,967 and 58,528 | 40,514 and 68,364 | 41,216 and 64,596 |

- **A reply appended to reads back what it has just written.** Each flush changes the same 1,270 leaves, under
  1,065 branches, and 98 in 100 of the pages it copies out of the file and sums are the ones the flush before it
  laid, summed and wrote. A flush as the app writes one reads back 16 in 100 from the commit before and 92 from
  that and the sixty-four before it; a step 50 and 91, and of its branches 58 and all.
- **By samples reading a page out of the file is 13.0, 10.8 and 10.8 parts in 100 of the three rows**, the copy
  a third of it, the sum a fifth, and half of all a get's time in the reply appended to. Not reading back what
  the store wrote is W26's second part, the owner's to decide (plan.md): this is what it is of.
- **What is free is crumbs.** 44 thousand extents of 1.3 pages each, of which a step is given 35 back and takes
  its 51 pages in runs of three: 17.7 calls to write them, where the commit's pages in one run would be one or
  two. Giving the 35 back is 8.0 parts in 100 of a step, each joined to its neighbours in two ordered maps of
  44 thousand and told in a third.

**W41. A key is looked for under a branch held as its page among numbers, each made by the first search that comes to
its separator and shared by every copy of the branch (2026-12-14, by the measurer).** From the table above: the
search of a branch a write holds as its page, 12.0 parts in 100 of a reply appended to and 7.4 of one as the app
writes it, more than half of it inside the library's compare, which a look called for a separator of a few bytes
lying wherever in the page its entry does.

**The piece.** A branch held as its page keeps a number for each separator but its fence, in their order: the first
eight bytes the separator has past what those separators share past the page's prefix, with the lowest bit set, and
nothing until a search has looked at the separator. A key is set against the page's prefix once (W40), against what
the separators share once, and its next eight bytes as a number are looked for among the numbers by a halving that
takes no branch on which half is next. A separator is read where it lies for its number by the first search that
comes to it and by none after, and to be ordered against a key whose number is its own. The fence is left out of
what is shared because under a fence of no bytes, which the first branch of every level has, the page's prefix is
of no bytes whatever the rest share. The numbers are of the page: every copy of the branch shares them.

**Built three times, each timed against W40's head, and the first two missed on a step** (`45a6ee6e`, `eb4654b7`
and `16da266e`: what was written before each, with the reading of the one before). Cycles fewer in 100, the four
ways of two processes a build; a minus is more:

| | Written, first | Read, first | Written, second | Read, second | Written, third | Read, third |
| --- | --- | --- | --- | --- | --- | --- |
| A reply appended to | 5.5 to 8.5 | 5.0 to 5.7 | 6.5 to 9 | 4.9 and 6.6 | 5 to 7.5 | 5.5 |
| A reply as the app writes one | 2.7 to 5 | 3.3 to 4.1 | 4 to 6.5 | 3.1 and 3.4 | 3 to 4.5 | 3.8 |
| A step | -0.5 to 1 | -2.1 to 0.0 | -0.5 to 1.5 | -2.1 and -1.5 | -0.7 to 1 | 0.1 |
| Instructions, a reply appended to | -2 to 3 | 1.4 to 1.5 | 3 to 7 | 0.9 and 0.7 | | 0.9 |
| Instructions, a reply as the app writes one | -2 to 3 | 1.3 | 2 to 5 | 0.5 and 0.7 | | 0.6 |
| Instructions, a step | | -2.4 to -1.8 | -0.5 to 1 | -2.0 and -1.2 | | -0.7 |

- **The first form** made every number as the branch was read, kept them in one run of bytes and went over all of
  them a search, with no branch taken on any.
- **The second** makes a number where a search looks, and halves. I wrote it from a guess at why a step was
  slower under the first, a pass over a hundred and fifty separators as each branch is read, and it read no
  better: within 1 of the first on the replies, and 0.8 to 1.3 slower on a step.
- **What both missed, counted at the full shape before the third was written** (a throwaway build that counts
  each branch held as its page, at its commit, by how often a key was looked for under it):

  | | A step | A reply flush as the app writes one | A reply flush appended to |
  | --- | --- | --- | --- |
  | Branches held as their pages | 34 | 86 | 2,018 |
  | Searches under each, the mean | 2.3 | 13.6 | 16.8 |
  | Branches searched once, in 100 | 66 | 17 | 2 |
  | Searches under the branches searched more than sixteen times, in 100 | 1 | 75 | 78 |
  | Separators a branch | 46 | 42 | 42 |
  | Numbers made a branch | 7.7 | 11.5 | 11.7 |

  A branch has some 45 separators, not a hundred and fifty: the numbers are 350 bytes, a halving looks at six,
  and there was no pass over a hundred and fifty to spare. And a step is three units inside one another and ten
  handlers, each of which sets a savepoint: the first change under a branch after a savepoint copies the branch
  (`Rc::make_mut`), and each copy asked for numbers of its own and copied them. A reply sets no savepoint. I had
  not read what copies a branch before writing either prediction.
- **The third** shares the numbers between the copies by a count of references, and takes no branch on which
  half a search goes to.
  It read as written on all three, one process a build this time, four builds by turns on one tree (the base,
  this, W42 over it and a trial over that; `ab-sides4.py`, 240 steps a round and 64 rounds, 50 and 20 replies
  of 240 flushes). By the clock, pair by pair: a reply appended to 5.4 parts in 100 faster, give or take 0.3;
  one as the app writes it 0.4, and 4.1 by whole replies; a step 0.6 slower, give or take 0.3, and 0.2 faster
  by whole rounds. The load: 0.6 fewer instructions and 1.4 fewer cycles.
- **A step is not faster for it, and what would make it so is named.** A step still runs 0.7 in 100 more
  instructions than W40's head and the same cycles: each of its 34 branches asks once for its numbers and reads
  two separators to find what all share, and two in three are then searched once. Setting nothing up until a
  branch is searched a second time would spare those, a first search going by the page as W40's does: at most
  the 0.7, by the count above. Not built: it is two ways to search one page, and the step's time is elsewhere.

**Counted** (`sought.rs`, `Db::separators_ordered`, each separator read where it lies in such a page; and
`counted.rs`):

| What | Before | Written | Read |
| --- | --- | --- | --- |
| Fifty puts over rows and a hundred gets inside a write, of keys told from every separator within eight bytes: separators read from their pages | 1,386 | 1 to 700 | 216 |
| The same fifty and hundred again in that write | 1,386 | 0 | 0 |
| 414 gets among separators of which some begin alike for more than eight bytes past what all share | 3,902, nine a get | four a get or fewer | 1,282, three a get |
| Asks of the allocator, a reply flush | 154 to 179 | one more a branch held | 159 to 184 |
| Asks of forty rows put again after a savepoint, more than with none | 205 | 190 to 203 | 196, nine branches copied |

**Held.** `tree.rs` holds the search to the order of the bytes over pages with a prefix and with none, under a
fence of no bytes and of some, whose separators share nothing or share bytes, are told apart within eight bytes or
only after, end where another goes on and end with a byte that is zero, each key a separator, one with a byte more
or fewer, or one that begins otherwise: 12,198 searches, each made twice, the second reading no more than a
halving among the separators with its number, and all the searches of a page reading fewer separators for their
numbers than the page has. `cells.rs` holds the number of a run of bytes to the order of the bytes wherever two
numbers differ, over every run of up to ten bytes of two values and runs of the greatest byte. A page whose
separators are out of order, which a store that laid it believes with no pass over it (W26), is answered an entry
it has. **Mutants by hand, with checks:** 27 of the first form, of which two lived and were answered (what a write
brings counted the numbers, held by nothing: the line is gone and the design says the bound counts none; an empty
page refused twice: once now); 45 of the second, all failing a case on the first run; five more of the halving
that takes no branch, all failing. The numbers shared and not copied is held by the count of asks: the case read
205 and failed before the change.

**W40. A key is set against a page's prefix once, and a look reads the separator alone (2026-12-14, by the
measurer).** From the table above: the search of a branch held as its page, and of a leaf. Each look ordered the
page's prefix against the key again, then what the cell holds, and to get at a branch's separator read the whole
entry, what it says of its child and its summary. `cells::past` now sets the key against the prefix where the
search of a page begins: what is left of the key past it, or, of a key that does not begin with it, how every key
of the page is ordered against it. `cells::order_past` orders a key of the page by what its cell holds against
that, and `cells::order` is gone. `Branch::key` reads an entry up to the end of its separator, as `Leaf::key`
reads a cell up to the end of its key, and both are what a look reads: of a page of the store (a get, a get by
parts, keys asked for together, the ends of a scan), of a branch a write holds as its page (`Over::under`) and of
a leaf it holds as bytes.

**Counted, written before it** (`c845d290`, three cases of `sought.rs`, failing; `Db::prefixes_ordered`):

| What | Before | Written | Read |
| --- | --- | --- | --- |
| 414 gets, of keys that are there and keys that are not, in a tree of three levels: prefixes ordered, in the 1,243 pages gone into | 5,838 | 1,243 | 1,243 |
| Fifty puts over rows inside a write | 703 | 150 | 151 |
| Fifty gets, and fifty deletes, inside that write | | 150 each | 150 each |
| A scan of ten rows, the mean of twenty | 33 | 16 or fewer | 16 or fewer |

The one more of the puts is the tree's name, looked for once in the catalog's leaf, which I did not count.

**Held.** `cells.rs` holds the two functions to the order of the bytes: every prefix, cell and rest of up to two
bytes of two values against every key of up to five, 21,609 orderings, the prefix counted once and the rest asked
for only where all before it is the key's. The format's tests hold a separator read alone to the entry's, over
every byte of a page made every value, and to refusing what is wrong up to its end and nothing past it.
Twenty-two mutants by hand, with checks: twenty-one failed a case on the first run. The one that lived set the
key against the prefix of a leaf read by parts before the rest of the leaf's head was copied: every prefix the
cases read by parts ended within the 256 bytes copied first, so both orders read the same bytes. A case of keys
that share three hundred bytes, of a tree wider than twice what a reader keeps, fails it with checks and without.

**In time, twice, and the cycles missed twice** (an M1 Pro under other work, a load of 13 to 40; W39's build
against W40's on the same tree, two processes a build, parts in 100 fewer the four ways; a minus is more):

| | Written | Read, first | Written again | Read, `Leaf::key` inlined |
| --- | --- | --- | --- | --- |
| Instructions, a step | 0.5 to 1.5 | 0.9 to 1.1 | 1.0 to 1.4 | 0.9 to 1.5 |
| Instructions, a reply as the app writes one | 2 to 4 | 2.9 to 3.0 | 3.0 to 3.8 | 3.1 to 3.4 |
| Instructions, a reply appended to | 3 to 6 | 4.2 to 4.4 | 4.3 to 5.5 | 4.6 to 4.7 |
| Instructions, the load | 0 to 1 | 1.3 to 1.4 | 1.4 to 2.0 | 1.4 to 1.6 |
| Cycles, a step | 0.5 to 1.5 | 1.2 to 1.3 | 1.2 to 2.0 | -0.2 to 0.6 |
| Cycles, a reply as the app writes one | 2 to 4 | -0.3 to 0.5 | 1.5 to 3.5 | -0.1 to 2.1 |
| Cycles, a reply appended to | 3 to 6 | -0.8 to -0.4 | 2.5 to 5 | 0.5 to 0.9 |
| Cycles, the load | 0 to 1 | -0.9 to -0.6 | 0.5 to 2 | -0.6 to 0.6 |

The instructions are as written, both times. The cycles are not, either time, and by the clock the replies are
within what two processes of one build differ by (0.7 to 5 parts in 100).

- **The first miss, in part: a call a look.** The search of a leaf read `Leaf::cell`, which is inlined, and W40
  has it read `Leaf::key`, which was not, and a release build has no link-time pass: W40's binary called it from
  fifteen places where W39's calls it from two, once a look, the key coming back through memory. Inlined
  (`bafbe253`, the second prediction in it), the reply appended to went from 0.4 to 0.8 more cycles to 0.5 to 0.9
  fewer. I had written the cycles as the instructions and not read the binary first.
- **The second miss: what W40 took out cost next to no cycles.** A prefix of a few bytes compared again, and a
  child and a summary read beside the separator, are instructions the processor ran beside what a look waits for,
  and W40 left what it waits for: the profile below has the search of a branch held as its page at 12.0 parts in
  100 of a reply appended to and 7.4 of one as the app writes it, more than half of it inside `memcmp`, which a
  look calls once, through the library's stub, for a separator of a few bytes; and the halving takes a branch a
  look that cannot be predicted. So W40 is held by its counts, as the fewest prefixes a search can order, and is
  next to nothing in time. I should have asked of the profile what a look waits for before writing cycles from
  instructions; the next piece's prediction is written from samples, not from instructions.

**What is left, by the profiles of W40's head** (2026-12-14, on a desk; the head of this piece, which has master
with the runs piece and W32 and W33; 38,640 samples of the step, 6,922 of a reply as the app writes one, 18,320
of a reply appended to; parts in 100 of each, a function with all under it):

| What | A step | A reply as the app writes one | A reply appended to |
| --- | --- | --- | --- |
| The commit, all of it | 61.3 | 54.3 | 48.0 |
| `pwrite` | 21.5 | 14.7 | 12.1 |
| The journal's record (`append_commit`) | 4.8 | 9.1 | 4.2 |
| `Space::release_young` | 8.0 | 3.1 | 2.0 |
| A page read from the file (`Store::page`) | 13.0 | 11.0 | 10.2 |
| of which under a get, of pages the write has not loaded | 8.7 | 6.9 | 9.8 |
| A get | 12.9 | 15.9 | 23.8 |
| A put | 18.3 | 18.9 | 27.0 |
| `load_given` | 8.1 | 8.5 | 4.8 |
| The search of a branch held as its page (`Over::under`) | under 2 | 7.4 | 12.0 |
| `memcmp`, wherever | 2.4 | 7.4 | 11.8 |
| `memmove`, wherever | 6.8 | 8.5 | 9.8 |
| The allocator | 8.0 | 6.8 | 6.3 |

- **A look calls `memcmp`.** Of the 2,203 samples of `Over::under` in the reply appended to, 1,275 are `memcmp`
  and its stub and 840 its own. A flush of that reply is some 7,500 acts, each going down the branches over its
  leaf. Two
  pieces follow from it: the first bytes of a separator compared where the look is, with no call; and a write
  that remembers the leaf its last key was in and the keys that bound it, so that a key between them goes down
  no branch.
- **A get inside a write copies the pages it reads.** A page the write has not loaded is read whole out of the
  file for a get (`Db::believed` under `get_on_page_with`): 8.7 parts of a step, 6.9 and 9.8 of the replies; of
  it a third to a half the copy, 15 to 21 in 100 the sum, 13 to 20 the zeroing #452 takes out. A page the commit
  before wrote has a new number, so it is not among the pages kept until it is read once. Not reading back what
  the store wrote is W26's second part, the owner's to decide (plan.md). How many of these reads are of pages
  the commit before wrote is counted above, at the full shape.
- **`release_young` is 8.0 parts of a step after the runs piece**, `Space::give` 7.6 under it.
- **The trace's own work is in the step**: 2.6 parts are `elmdb_on_lmdb::packed`, the harness compressing a value
  inside what is timed, on both stores' sides alike.

**W29. A leaf says in its header whether every value of it is here (2026-12-13, by the kernel's writer; format 8).**
Found in a plant at each commit's `reached`: the reply flushes walked 281,124 cells to find what lies elsewhere, and
98.5% of them were in leaves with no value elsewhere, each walked to learn that. Bit 0 of a leaf's header byte 1 now
says every value of it is here. The writer sets it where no cell it pushed has a value elsewhere, an empty leaf too;
a change in place that lays a value elsewhere clears it, and one that takes one out leaves it clear and says so. The
commit settles such a leaf where it writes it, reading its cells up to the first that lies elsewhere, once until the
leaf changes again (a commit builds what it writes twice, counting and then writing). A leaf no change took a value
elsewhere out of is never settled. `lying` reads no cell of a leaf that says it. A page that says it falsely is
refused both ways: a cell whose value lies elsewhere under a set bit, by the format's cell readers; and a clear bit
with no value elsewhere, by `believe_leaf` to a read and by `load_given` to a write that takes the page in as
bytes, from what `laid_with` already gathered. A write that takes it in as rows lays it again with the bit as its
rows say. **Written before it** (`5b9af0f` and `c377f06`, failing): no cell read of a leaf that says it, and the
reviewer's input counted. **Read**, by `Db::cells_read` in a build with checks, master `84839ca` against W29: the
every-leaf commit of 4,000 rows, 49 leaves reached, 3,983 cells to 0. On the reviewer's input, a leaf of 60 rows
whose one value elsewhere is under its greatest key: 50 rows put over beside it, 61 and 61; that value put over
short, 60 and 120, the one settle; the commit after, 60 and 0. **Defects found in review and fixed before it
landed:** the settle's reads not counted (a mutant settling always survived; counted now around `with_placed`); a
leaf settled at both builds of a commit, 180 where 120 (settled once until it changes); and the reviewer's input, a
leaf forged to clear the bit with none elsewhere and met first by a write, which a build with checks panicked on and
a release build committed as a page it then refused (refused now as the write takes it in). **Mutants by hand, all
failing a case:** sixteen of the format, against its `changing` cases and the golden; ten of the kernel: `lying`
ignoring the bit; settling never, and always; a take never said; the cache never kept, never reset, and its "every
value is here" not put back on the page; `believe_leaf` not holding the bit; the write's refusal gone, failing in
both builds; and no settle where a page is placed. Settling always survived until the settle's reads were counted. **In time: not read**; the reading is the
paired measure's next run.

**W32. A sum is three words at a step (2026-12-13, by the measurer).** Found in the profile above: CRC32C is 7.9
parts in 100 of a step, by the processor's instruction already, one word at a step. The instruction answers three
cycles after it is asked and the processor begins one every cycle, so a sum whose every word waits for the word
before leaves two in three of the processor idle. A long input is now three runs one after another, each summed
from nothing while the other two are, and the three joined: a CRC is linear over XOR, so a run's sum carried over
the zeros of what follows it, XORed with what follows summed from nothing, is the sum of both, and carrying over a
fixed count of zeros is four lookups in a table made when the crate is built (`hardwood_sys`, `Carry`). Runs of
1,360 bytes, three of which are a 4 KiB page but its last word, and of 128 for what is shorter. It is what ISA-L
and Adler's `crc32c.c` do; they join by a carry-less multiply, a second instruction to ask the processor for, and
the tables ask for none. **Written before it** (`f0da518`, two count cases failing): the steps a sum takes, each
waiting for the one before, counted in the crate's tests: a 4 KiB page 519 to 179, a 16 KiB page 2,047 to 687,
every length to three pages no more than a third of its words and 54; a page summed alone 0.48 µs to 0.18; a step
unsynced 5 parts in 100 shorter, give or take 1.5; and, written here before the timing below had loaded, a flush
as the app writes it and a flush appended to 4 parts shorter each, give or take 1.5. **Read:** 179, 687 and the
bound, as written; a page's 4,088 bytes 479.5 ns to 169.8 ns (8.5 GB/s to 24.1), where 0.48 and 0.18 µs were
written. It is the format's sum on every length to three pages and from every place in a word, which the crate's
cases held before and hold now. **Mutants, twenty by hand, all failing a case:** each carry left out, the two
later runs swapped in the join or begun from the sum so far, a carry over a byte too few or a bit too many, each
run with the other's table, three faults in how a table is made, the wrong polynomial, three runs taken only where
more than three are left, either length of run alone, a run's words into another's sum, a run's word left out, the
rest taken from the wrong split, and the sum not inverted back.

**W33. The entry a key is under is found by halving (2026-12-13, by the measurer).** `under`, which says which
entry of a branch in memory a key is under, asked one separator after another from the first: 35 of a branch of
seventy at the mean, each a compare of keys. The separators are in order, so it halves. **Written before it**
(the commit before the change, its count case failing): no more asked of than the count of entries after the first
has bits, 7 of seventy; 0.4 parts in 100 of a step, which a timing will not tell from none. **Read:** 7, by a
halving written out. **Where the prediction missed:** the library's `partition_point` was the change first made,
and the case refused it: it asks once more after it has halved to one, eight of seventy, wherever the count is not
a power of two. Of `n` separators there are `n + 1` places a key may be, and as many asks as `n` has bits is the
fewest that tells them apart. **Mutants, eight by hand, all failing the case:** the fence asked of, one entry too
far, the halves taken the wrong way, the last entry never asked of, one after another from either end, a cut at a
quarter, and the library's.

**W32 and W33 in time (2026-12-13, an M1 Pro under other work, a load of 5 to 27).** One side of the paired measure
built from master `dc948ec` and one from it with W32 and W33, each loaded with the same trace, and each the only one
working at any moment: for a row, 240 things unkept on each, then blocks of 64 things, the two taking turns a b b a,
each thing timed by its own side. A thing of one side is the same thing of the other. A step is read by pairs: the
mean of the logarithms of each pair's ratio, give or take two of its standard errors. A reply is read as
`speed-step-and-reply` reads it, whole: its 240 flushes summed.

| Row | Read of | Master, median | With W32 and W33 | Shorter by, in 100 | Written before |
| --- | --- | --- | --- | --- | --- |
| A step, nothing synced | 7,680 steps a side | 684.1 µs | 656.5 µs | 3.6 by pairs, give or take 0.5; 4.0 by the medians | 5.4, give or take 1.5 |
| A reply as the app writes one | 32 replies a side | 470.84 ms | 458.12 ms | 2.7 by the medians; 3.3 at the median of each reply against the same reply | 4, give or take 1.5 |
| A reply appended to | One and a half a side | 9.17 s | 9.30 s | Not read | 4, give or take 1.5 |

- **The step and the reply as the app writes it are within what was written, both at the low end.** **Why low:** the
  7.9 parts called CRC32C were two functions. 6.8 is the processor's instruction, which W32 makes 2.4; 1.1 is the
  format's sum by tables, in the space's chain read and in a leaf laid again in memory, which W32 does not reach. So
  4.4 and W33's 0.4 was what to write of a step.
- **The reply appended to is not read.** 360 flushes a side are one reply and half of another. It is read again of
  2,400 a side, ten replies, and until then its prediction is neither held nor missed.
- **A reply as the app writes it is its folds.** Of its 240 flushes, the eight or so that fold the segments into the
  message are 10 ms to 50 ms each where the flush at the median is 0.28 ms, and they are 79 parts in 100 of the
  reply's time. A flush at the median is 4.1 parts shorter by pairs, give or take 0.65, and is not what the row
  reads. So the profile's shares of this row are a fold's, a large write, and so are the appended row's, whose
  every flush is one of 12 ms to 53 ms.
- No side of LMDB was in this reading, so no row's ratio to LMDB's is read here. That is the paired measure's.

**W32 and W33 again, by instructions and cycles (2026-12-14, the same M1 Pro, other work running on it).** Five
builds of the paired side loaded at once with the same trace and timed by turns: master `dc948ec`; it with W32 and
W33; then with W34 as well (#450); with W35 and W36 (#451); with W37 (#452). For a row, 240 things unkept on each
side, then blocks every side runs once each, in a ring begun one further on at each block and turned round every
fifth: a step in 240 blocks of 64, a reply as the app writes one in 50 blocks of its 240 flushes, a reply appended
to in 20. Kept for each block beside its times: the instructions retired and the processor's cycles its side ran
in it (`proc_pid_rusage`), which no reading before this had. What each piece was written to do is in the commits
`ffe32477`, `82bb9cec` and `c10a571c` of `scratch/time-e`, pushed before the run; what it read is in `fb5a691f`.

| Row | Read of | Master, median | With W32 and W33 | Time shorter by, in 100 | Instructions fewer | Cycles fewer | Written before |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A step, nothing synced | 15,360 steps a side | 723.2 µs | 681.9 µs | 5.6 by pairs, give or take 0.35 | 1.8 | 5.3; 4.7 block against block | Time 5.4, give or take 1.5; instructions the same within 0.5; cycles 3 to 5 |
| A reply as the app writes one | 50 replies a side | 456.63 ms | 432.11 ms | 5.4 by the medians; 4.8 block against block | 3.2 | 4.4 | Time 4, give or take 1.5; instructions the same within 0.5; cycles 2.5 to 4.5 |
| A reply appended to | 20 replies a side | 8.107 s | 7.911 s | 2.4 by the medians; 3.0 block against block | 4.0 | 2.9; 2.7 block against block | Time 4, give or take 1.5; instructions the same within 0.5; cycles 3 to 5 |
| The load | Once a side | 1,474 s | 1,448 s | Five loading at once | 1.7 | 2.1 | Not written |

- **The reply appended to is read, and is inside what was written, at its low end as the other two were.** A
  reading of ten replies a side between the two runs had it 1.0 shorter, give or take 0.5 (8.126 s to 8.050 s),
  which would have been a miss. This one, of twenty, has 2.4 to 3.2 by three ways of reading the time, and 2.9
  parts fewer cycles. The first of the two was the time's noise and not the piece.
- **What a time is worth here.** The step reads 5.6 by pairs where the reading above, of the same two builds, had
  3.6: two parts apart, with half a part of give or take on each. A build read against itself on this machine is
  one to three parts from itself in time. Instructions are the same from block to block to a part in a thousand,
  and cycles to a part or two in a hundred: a piece is read by those from here on, and its time is said beside
  them.
- **Where the prediction missed: instructions.** Written the same within half a part; read 1.8, 3.2 and 4.0 parts
  fewer. W32 takes few: a sum is one instruction a word however the words are taken. It is W33. Asking one
  separator after another was thirty-five compares of keys a branch where halving is seven, each a call of some
  tens of instructions that the processor runs in a few cycles, having the keys in its cache and the branch
  guessed: a far larger share of what a step retires than of what it waits for. W33 was weighed by its time, 0.4
  parts of a step, and its instructions were not counted. So the two pieces are read apart by the two columns:
  the cycles are nearly all W32's, and the instructions nearly all W33's.
- **Each reply row is the processor's whole time.** The cycles a side ran in a reply, all its threads together,
  are 1.08 to 1.14 times what one processor delivers in the reply's clock time; and in the profile of the row the
  thread that writes is in the door or in the trace for 98.5 parts in 100 of its samples, and waiting to be told
  the next thing for the rest. Nothing of a reply's time is waiting on the file, whose pages are in memory. What
  LMDB is ahead by on these rows is work, and none of it is the device.

### What a reply flush as the app writes it asks for

2026-12-11, master `dbb4ac6`, the kernel over the counting system
(`a_reply_flush_as_the_app_writes_it_asks_for_twelve_times_what_it_writes` in `crates/sys/tests/counted.rs`): the
flush `Trace::streamed_reply_as_the_app_writes_it` makes, by hand, over 20,000 rows, as many links and 200 texts.
A flush that does not fold reads the message and puts three keys: a segment of 78 bytes and the two keys of its
link. **Written before the run:** 8 to 10 pages to the data file and about 400 bytes to the journal. **Read:** 10
pages, as written, and 300 bytes where about 400 were written: 183 of them are the three keys and the
segment, and 117 the record's own. What was not written and is the finding is what it asks of the allocator, in a
release build:

| A flush | To the data file | To the journal | Pages into rows | Pages copied | Asks | Bytes asked |
| --- | --- | --- | --- | --- | --- | --- |
| That does not fold | 10 pages in 4 to 8 writes | 300 bytes | 5 | 9 | 1,470 to 1,580 | 490,000 to 532,000 |
| That folds 32 segments | 15 or 16 pages | The text and 5,003 bytes | 7 | 12 | 4,040 | 1,010,000 to 1,030,000 |

So a flush asks for twelve times the bytes it writes. One flush's asks by size: 1,393 of under 256 bytes
(86,037 bytes together), 55 of under a kilobyte (25,408), 43 of under a page (77,088), 17 of a page (69,632), 32
of more than a page (237,696). Those of a kilobyte or more, by the line that asks:

| Where | Asks | Bytes | What it is |
| --- | --- | --- | --- |
| `build.rs:799`, `write_below` | 26 | 124,928 | `below.extend(written)`: a branch's entries gathered again one child at a time into a vector made with no room, which doubles to hold them |
| `build.rs:119`, `put_out` | 4 | 49,152 | The run's buffer, doubling as pages join it (W13 names it) |
| `store.rs:633`, `Store::page` | 9 | 37,008 | A page copied out of the file, one ask each (R7) |
| `read.rs:225` and `:226` | 7 | 33,616 | A leaf turned into rows |
| `laid.rs:254` and `:255`, `with_placed` | 7 | 37,312 | A leaf's page copied, and its rows gathered beside it |
| `laid.rs:367` | 5 | 20,560 | A row held for a change |
| `build.rs:731` and `:734`, `write_branches` | 8 | 29,328 | A branch's page and its parts |
| `space.rs:166`, `cuts.rs:65`, `chain.rs:583` and `:588` | 13 | 30,080 | The space kept and the cuts |

The 1,393 small asks were not traced by line. `write_out`'s arm for a child that is a page, which copies its
fence (`fence.to_vec()`), is asked once for every child of every branch written, and a flush writes four or five
branches of some hundred children each.

**What this flush is not (corrected the day it was written).** It is the trace's flush by hand and leaves out
what the measuring program adds to it: the program runs every commit through `ElmdbOnLmdb::plan`, for the door as for
LMDB, so a text put carries the writes of its text index and its trigram index. The flush above has none. It
writes 10 pages where the program's mean over a reply is about 120 a flush ([The floor](#the-floor)), so nearly
all of that row's pages are the fold's, one flush in 32 and a few thousand pages each, as the text put whole's
2,340 a flush are. So the two reply rows and the step with nothing synced are one gap: what a commit pays for
each page when it changes a row in each of many leaves, 51 µs a page against LMDB's 9 when Part 1 read it. What
is counted above is true of the 31 flushes in 32 that do not fold, which are a few pages in a hundred of the
row. W13 and W14 take asks from those pages and are not what the reply rows wait for. The piece they wait for
is the one the commit's time split on master names, which is taken next and goes ahead of both in the order.

**The small asks, traced by line** (2026-12-11, the same flush, with `write_below` given its room and a page
put straight in, a trial on a copy that is not pushed): 338 at `fence.to_vec()` in `write_below`, one a child
kept, which only a key borrowed from the branch would take away; 330 at `laid.rs:284` under `with_placed`
(`laid.rs:255`), every row's key gathered when a laid leaf is written; 175 at `read.rs:69` under `read.rs:232`,
a leaf turned into rows; 32 at `cuts.rs:65`. The guess above, that the copied fences were all of them, was a
third right. With the trial a flush asks about 1,170 times for about 360,000 bytes, so both of W14's figures
written below are missed by what it alone can do: under 900 and under 300,000 want the laid leaf's rows too.

### What a reply flush's plan is, and where the door's time in it goes

2026-12-11, master `66ca722`, the measuring program in a copy that is not pushed, at a tenth of the shape (6,860
entities, 750 messages), the door and LMDB running each plan in turns. Two runs, one loaded and one with nothing
else of ours running (load 7 on 10 cores).

| Row | The door, a flush | LMDB, a flush | Of LMDB's | What a flush's plan asks of the text index |
| --- | --- | --- | --- | --- |
| A reply appended to | 62.3 ms (53.6 loaded) | 10.4 ms (8.3) | 6.0 (6.4) | 3,431 gets, 3,364 puts, 67 deletes |
| A reply as the app writes one | 3.54 ms (3.65) | 0.49 ms (0.48) | 7.2 (7.6) | 119 gets and 100 puts at the mean: the fold's, once in 32 |

Beside the text index a flush asks 35 gets and 34 puts of the trigram index and a dozen acts elsewhere. So the
two reply rows are one thing: some 6,900 acts on one tree in one write, and the commit of the leaves they
leave. The door pays 9 µs an act with the commit in it, LMDB 1.5.

The door's time in the reply appended to, sampled for 40 seconds (23,684 samples in `door::run`):

| Where | Of the door's time | What it is |
| --- | --- | --- |
| The commit | 63% | |
| of which the tree's build and write | 40% | `Builder::commit`: every changed leaf written out and its branches |
| of which `File::sync_all` | **17%** | Real syncs, in a row that asks for none: 14.8% under `Hold::checkpoint_if`, in three syncs, and 2.1% making a journal segment |
| The puts | 24% | `Db::put`, `change_with` |
| The gets | 11% | Most of it the value copied out for the caller |

And by the function the time is in, whatever called it:

| Function | Of the door's time | Called from |
| --- | --- | --- |
| `fcntl` under `File::sync_all` | 17% | By caller, of 3,992 samples: `Store::sync` under `checkpoint_if` 2,091 (8.8%), the data file; `Hold::synced` under `checkpoint_if` 949 (4.0%); `Journal::sync` under `checkpoint_if`'s `under_the_sync_lock` 461 (1.9%); `journal::make` under `Journal::ready` 491 (2.1%), a new segment's sync and its directory's |
| `Leaf::lies` | **12%** | `Changing::new`, twice a change: once inside `Leaf::laid` and once for where the last cell begins; and `Leaf::room` under `Buffer::weight` |
| `Buffer::cell` with the `Leaf::open` under it | 6% | `write_out`, and the walks of a laid leaf's cells |
| `pwrite` | 2% | The pages out |

**Two findings.**

- **W15. A change to a leaf that lies whole walks every cell of it twice.** `Changing::new` holds the page to
  `Leaf::laid`, which walks each cell and the bytes between the slots and the lowest, and then calls `Leaf::lies`
  again for where the lowest begins. A write that puts 3,400 keys into leaves of a hundred cells walks 680,000
  cells to change 3,400. What a `Laid` holds was held when it was made and is changed only through `Changing`,
  which keeps it laid, so the walk can be made once a leaf and where the lowest cell begins kept beside it.
  **Written before it is built:** `Leaf::lies` from 12% of the door's time in this row to under 1%; a flush of
  the reply appended to 62 ms to under 56, at this shape, with nothing else changed.
  **Built (2026-12-11, by the measurer, the owner having given it the write path's pieces that day).**
  `Leaf::low` reads where the lowest cell begins from the last cell's slot, `Leaf::room_held` and
  `Changing::held` use it and look at no cell, and `laid.rs` calls them where it called `Leaf::room` and
  `Changing::new`. A leaf is held laid by the one look made when it is read (`read.rs`), and a build with checks
  makes the look still at every change, as an assertion. Read, the same copy and shape, loaded (load 22 to 41
  on 10 cores, where the reading before was at 7):

  | | Before | Written | Read |
  | --- | --- | --- | --- |
  | `Leaf::lies`, samples of the door's | 2,850 (12%) | Under 1% | 251 (1.1%): the look at read, which stays |
  | A flush of the reply appended to | 62.3 ms, 6.0 of LMDB's | Under 56 ms | 59.5 ms, 5.7 of LMDB's, loaded |

  **Read again quiet** (load 3 to 14 on 10 cores), master and this piece in the one sitting, each twice, 480
  flushes a reading, the copy printing a line a commit in both:

  | A flush, quiet | Master | With W15 |
  | --- | --- | --- |
  | The reply appended to | 55.2 and 54.1 ms, 6.3 and 6.6 of LMDB's | 49.5 and 49.7 ms, 6.0 and 5.8 |
  | The reply as the app writes one | 3.64 and 3.47 ms, 7.1 and 7.1 | 3.13 and 3.27 ms, 6.5 and 6.5 |

  So the piece takes 5 ms of a flush, 9%, where 12% was written, and the figure written is met: under 56 ms.
  The 62.3 ms it was written against was that sitting's; master reads 55 in this one, which is why the piece is
  held to master beside it and not to that. The part of the 12% not found is `Leaf::lies` under the look at read,
  which stays, 1.1%, and what is left is inside what two readings differ by.
  Mutants, four, each caught in both builds by
  `a_leaf_changed_where_it_lies_is_the_writer_s_bytes_for_its_cells`, which takes every other seed's leaf through
  `Changing::held` and holds its room and its count to what the look gives: the first cell's slot for the last's,
  an empty leaf's low as nothing, `room_held` without the slots, `held` taking the end of the page.
  **Landed (#407, 2026-12-11), and read on the runner** at its head 931b6f9 (run 48877779025, the whole shape,
  nothing synced; the run is marked failed because the rows do not hold): a step of ten handlers 5.16 ms against
  LMDB's 2.34, 2.2 of it; a reply as the app writes one 3.29 s against 405 ms, 8.1; a reply appended to 46.3 s
  against 6.29 s, 7.4. Master read 2.5, 12.1 and 9.9 that day, and W9's head 2.3, 10.5 and 10.5. Each is another
  machine's reading, so the ratios are what is held beside each other, and no more than their direction.
- **W17. A laid leaf written makes a row of every cell, which only a check reads.** Found in the sample taken
  with W15 in (21,738 samples of the door's, loaded): `Buffer::with_placed` made `(key, value)` of every cell of
  every laid leaf a commit writes, two asks a cell, and `write_laid` read them only inside
  `if cfg!(debug_assertions)`. `Buffer::key` and `Buffer::value` were 2,493 samples together, 11.5%, with the
  allocator's share on top. The writer's: `crates/kernel/src/tree/laid.rs` and `build.rs`.
  **Written before it was built:** the ordinary reply flush of the count test from 1,107 asks to under 850 and
  from 360,000 bytes to under 340,000, in release; `Buffer::key` and `Buffer::value` from 11.5% of the door's
  samples to under 2%; a flush of the reply appended to from 59.5 ms to under 54 at a tenth of the shape.
  **Built (2026-12-11, by the measurer).** `with_placed` returns the page and its sum, and `rows_placed` makes
  the rows where a check asks. The count test was given the written figure first and failed at 1,107 asks.

  | Release | Before | Written | Read |
  | --- | --- | --- | --- |
  | An ordinary reply flush, asks | 1,107 | Under 850 | 806 to 829 |
  | An ordinary reply flush, bytes asked | 323,000 to 400,000 as the text grows | Under 340,000 | 322,838 to 377,110: **a miss at the long end** |
  | A flush that folds, asks | About 3,500 | Not written | 2,951 to 2,960 |
  | A large value put whole, asks | About 390 | Not written | 301 to 314 |

  The bytes miss because the figure written was the first flushes' and the text asked for grows by 234 bytes a
  flush; the rows were 30,000 bytes a flush of it, which is what went. A build with checks asks as it did.
  Mutants, two, each failing the reply flush's count and the large value's in both builds: `with_placed` making
  the rows again, and `write_laid` asking for them outside the check.
  **Read quiet** beside W15 and master in the one sitting (load 3 to 14), each twice: the reply appended to 41.6
  and 41.9 ms a flush, 5.1 and 4.8 of LMDB's, where W15 alone read 49.5 and 49.7; the reply as the app writes one
  2.84 and 2.93 ms, 5.5 and 6.0, where W15 read 3.13 and 3.27. Under 54 ms was written: met, and by 12 ms more
  than written, the allocator's share having been left out of the figure. `Buffer::key` and `Buffer::value` are
  293 of the door's 16,615 samples with it in, 1.8%, where under 2% was written.
- **Where a flush's time is with W15 and W17 in** (the same copy and shape, 30 seconds sampled, quiet; the door
  16,610 samples for 41.7 ms a flush, LMDB 3,776 for 8.4 ms; time itself, not what calls it):

  | What | The door, ms a flush | LMDB | What it is |
  | --- | --- | --- | --- |
  | The forced checkpoint | 8.2 | none | W16: this shape's, one in 3.8 flushes |
  | The journal's append | 2.3 | none | 1.2 of it a segment made and synced, one in 4.9 flushes |
  | Cells read one at a time | 4.2 | | `Buffer::cell` and the `Leaf::open` under it: 71% under `write_out`, 25% under `reached` |
  | A leaf's first touch | 5.2 | | Copied out and zeroed 1.5, summed 0.7, and walked three times, 3.0: `believe_leaf`, `Leaf::laid`, `Leaf::lies` |
  | The allocator | 2.9 | | |
  | Bytes moved | 2.4 | 0.7 | |
  | Blake3 | 1.2 | none | A leaf's hash moved by each change, and the journal's chain |
  | Keys compared | 1.6 | 2.0 | Level |
  | The system's writes | 1.2 | 3.5 | The door ahead: runs written whole |
  | The sum of a page written | 0.7 | none | |
  | Everything else | 11.7 | 2.2 | No function over 0.5 ms; the largest are closures the sample does not name, 1.9 |

  **The gap is not the file.** The door spends a third of what LMDB does in the system's writes. All of it is
  work a leaf rewritten costs in the door's own code. Counted in the same copy: a flush of the reply appended to
  places 1,489 pages at the mean, 1,234 of them laid leaves, 232 branches and 23 of values, from 340 at the first
  flush to 2,297 at the last as the text grows; 3,400 puts rewrite a leaf to every two or three of them. A commit
  also builds its tree twice, once counting (`plan.counting`) and once writing, and what of the 11.7 that is has
  no reading yet.
  **What LMDB does not do** is 5 ms of the 33.5 that is not the checkpoint: both sums, a leaf believed when read,
  Blake3, the journal less its segment. So the floor at this page size is not LMDB's time by the pages written;
  it is that and 0.6 of LMDB's flush. Pieces, each the writer's or the measurer's as named when begun:
  - **W18. Cells read one at a time at a commit: 4.2 ms.** `waiting`, `has_long_keys`, `rests_lying`, `spills`,
    `elsewhere` and `reached` each walk every cell of a leaf written, each cell opening the leaf again. A count
    held with the buffer of its cells that have anything elsewhere answers a leaf that has none with no walk.
    Written: under 0.5 ms.
    **Built (2026-12-11, by the measurer).** No state is added: a buffer already holds the values beside it, the
    long keys with no place and every long key's rest, so `waiting` reads no cell where the first two are
    empty, `rests_lying` and `kept` none where the third is, and `elsewhere` and `spills` read each cell once
    from the leaf opened once. Counted by `Db::cells_read`, a count of a build with checks beside
    `Db::reached_laid`: a commit putting over every twentieth of 4,000 rows read 27,887 cells, and the test,
    written to at most 4,000 first, failed there; it reads no more than 4,000 now. Read quiet (load 5 to 7),
    W17 between two of W18: the reply appended to 41.65 ms a flush with W17 and 36.98 and 36.86 with W18, 5.0
    of LMDB's to 4.5; 4.7 ms gone where 3.7 was written, the allocator's and the copy's share under those walks
    not having been in the figure. `Buffer::cell` and `Leaf::open` are 121 of the door's 15,403 samples, 0.3 ms where under 0.5 was written,
    with it in. Mutants, six, against the kernel's whole `all`: `waiting` forgetting the rests with no place,
    forgetting the values held, no rest lying where it lies, and what lies elsewhere missing the last cell, each
    failing three or more of `account` and `appends`; and `waiting` walking every leaf and long keys looked for
    in every leaf, each failing the count's test and no other.
  - **W19. A leaf walked three times when first touched: 3.0 ms.** One walk can believe it, say it is laid and
    say where its lowest cell begins. Written: under 1.2 ms.
    **Built (2026-12-11, by the measurer; #410, merged).** Not one walk for all three: the read's walk stays,
    being what a read is held to whether or not a put follows. What went is the load's second. `Leaf::laid_with`
    is `Leaf::laid` giving each cell as it looks, so the look gathers what lies elsewhere; and where the store
    holds the page's structure at its checksum and stamp, which `believe_leaf` alone sets, the loop that held
    each value's pages to the file, read each key's rest and held each key after the one before is not run
    again. A leaf nobody read is walked twice as before. Counted by `Db::leaf_walks`, a count of a build with
    checks: 52 leaves read and then put were walked 104 times, the test written to 52 first failed there, and
    they are walked 52 times now. Before it was built the figure written was taken back from under 1.2 ms left
    to about 2.0, a millisecond gone, since the read's walk stays. Read quiet (load 5 to 11), W18 between two
    of W19: the reply appended to 37.06 ms a flush with W18 and 34.95 and 35.02 with W19, 4.39 of LMDB's to
    4.23; 2.1 ms gone where 1 was written. **Why it missed:** the second walk compared each key with the one
    before and read the cell before again to do it, and that time was in the ledger under keys compared and
    cells read, not under this piece. With it in, `believe_leaf` is 579 of the door's 14,996 samples, 1.35 ms,
    and `load_given` 222, 0.5 ms: 1.9 ms of a leaf's first touch walked where 3.0 was.
    Mutants: five of `laid_with` against the format's `changing` in both builds (a cell apart let through,
    which survived until a leaf with nothing else amiss was written; the bytes between not looked at; the
    prefix not looked at; the first key taken for the last's; the last cell not given), and three in the
    kernel against the whole `all` (what lies elsewhere not noted, and a long key's rest not brought, each
    failing four of `account`; a leaf nobody read loaded as if one had, failing the count's test).
    **A gap it showed, closed with it.** No case put into a leaf whose keys are out of order, so the load's
    order check could be taken out and nothing failed. A case in `tree/load.rs`,
    `a_put_into_a_leaf_whose_keys_are_out_of_order_is_refused_read_first_or_not`, plants a leaf laid by the
    writer with its two keys' bytes changed over and sealed again (`Db::plant` reads no page, the writer's
    pointer), and expects `NotTheTree` of the put, read first or not. It fails that mutant and the one above.
  - **W20. The allocator: 2.9 ms.** W13's copies are in it, and a `Vec` of fences and one of pages a leaf.
    Written: under 1.5 ms.
    **Built (2026-12-11, by the measurer): the fences a build gathers.** `write_below` copied the separator of
    every child of a branch it wrote, changed or not, into a `Vec` of its own, in the counting build and again in
    the writing one, and each node written came back in a `Vec` of one. A fence is borrowed from the node it came
    from now (`Fence`, a `Cow`), and `write_out` and `write_laid` push what they write into the parent's vector.
    Written before it was built: an ordinary reply flush of `counted.rs` in release from 806 to 829 asks to under
    400, and a flush of the loaded shape about 1.2 ms less. The count's case, set to that, failed at 822. Read:
    450 to 473; a flush that folds 2,455 to 2,464 where 2,951 to 2,960; a large value put 191 to 205 where 301 to
    314. **Why the count missed:** counted by size for one flush, about 216 of what is left is of a key's size
    and is not the build's. A branch read into a node copies every separator out of its page (W24, below). The
    same count has 31 asks of a page's size in a flush that writes 10 pages, which is W21 read another way.
    Read quiet (load 5 to 7), before it and with it by turns: the reply appended to 35.49 and 33.79 ms a flush
    before, 32.24 and 31.58 with it, 4.2 of LMDB's to 3.9; 2.2 to 3.2 ms gone where 1.2 was written. **Why the
    time missed:** each ask not made is also a free and a copy not made, and the `Vec` of one a node written was
    not in the figure.
    Mutants, six. A child not changed with its fence copied fails two of `counted`. A laid leaf's fence copied,
    written or counted, failed nothing: two asks a leaf, under what the flush's count moves by. A case that
    writes every leaf of a tree in one commit (27 leaves, 54 asks more with the copy, where commit to commit it
    moves by ten) fails both; it reads 3,674 to 3,684 asks in release, eighteen a row put over itself. A child
    that came to nothing not seen to fails three of `tracked`. What a node keeps told of every sibling before it,
    and nothing kept at all, failed nothing in the kernel's whole `all`, **and the second failed nothing before
    W20 either**: no case held that an entry's interval stays where its keys do. A case in `tracked.rs`,
    `a_change_in_one_leaf_is_not_said_of_another_leaf_under_its_branch`, holds it now, three levels deep: a
    value changed in one leaf, and `changed_since` of a range in another leaf under the same branch says no.
    Both fail it.
    `count_cells` is moved above `reached`'s doc comment, which it had come between (the writer's finding on
    #411).
  - **W21. A page's bytes moved: 2.4 ms against LMDB's 0.7.** `with_placed` copies the page it writes, and a
    load copies it out of the map. Written: under 1.5 ms.
    **Where, with W18 in** (15,403 samples of the door's): the allocator with the zeroing it asks for is 1,860,
    12%, 4.5 ms, and moves 1,055, 2.5 ms. By what they are under: `write_below` and `write_out` 441 of the
    allocator's and 192 of the moves, a `Vec` and a copied fence a child and the page copied to be stamped;
    `put_out` 168 and 111, and a `realloc` moving 143 more, the pages of a run gathered into one buffer that
    grows as it is filled; a page read to be believed 147, a buffer zeroed and then copied into; a put 148, the
    key and the value copied (W13); `Laid::change` 59 and 121. So a leaf rewritten is copied out of the map,
    copied where a mark or the store shares it, copied to be stamped and copied into its run: four times its
    bytes, where LMDB copies a page once. A page's size asked of the allocator and given back takes its slow
    path, which reads the clock (`mach_absolute_time`, 175 samples).
    **Its first part built (2026-12-12, by the measurer): a run's buffer asked for once.** `put_out` gathered a
    run of pages into the first page's `Vec`, which grew by doubling and was moved each time. It asks once at
    the run's length now, and a page alone is written from where it is. Written before the change: an ordinary
    reply flush's bytes asked under 330,000 in release where they were 342,064 to 396,336, and 0.4 ms a flush.
    The count test was given 330,000 first and failed. **Read: 313,192 to 351,280**, a miss at the long end: a
    run was taken for all ten pages of a flush, and a flush's pages lie in several runs. A large value put
    whole asks 257,456 to 264,616 bytes from 282,328 to 343,472. **Read quiet for time**, by turns: with W24
    alone 32.97 and 33.46 ms a flush, with this 32.04 and 32.73: 0.8 ms where 0.4 was written, and two runs
    apart by 0.7 cannot say more than that it is not slower. Mutants, four: the buffer growing as it is filled,
    failing two counts in both builds; and against the kernel's whole `all`, a run taking a page that does not
    follow, a run written a page on, and a page alone not written. What is left of W21: the page copied to be
    stamped, the page copied out of the map, and the run's buffer itself, which a write of several slices
    would not need (the system's `File::write` takes one).
  - **W22. A segment of 1 MiB is made and synced every 4.9 flushes: 1.2 ms.** A larger segment.
    The kernel's writer's. **Written before any code:** the door makes segments at 16 MiB (`journal::SEGMENT`)
    where it made them at `journal::LEAST`, 1,048,680 bytes; so 97 × 1,048,680 / 16,777,216 = 6.06, 6 or 7 made in
    480 flushes of the reply appended to and 5 or 6 in the load before them, where 97 and 86 were; the making's
    time a flush from 1.2 ms to under 0.1, and a flush about 1.1 ms less. Counted on the simulated system
    (`checks/tests/segments.rs`, `cost.segment-made-once-in-fifteen-mib`): 60 commits of 300 KiB make one segment
    at 16 MiB and 19 at the least, as written. design.md had said segments were made ahead of need, off a commit's
    path, which the code never did; it now says they are made at the seal, under the writer lock, which
    `journal::make` handing the length it asked to the grow depends on. The feed's cap stays 64 MiB, now counted in bytes: 4 of the door's segments, 63 of the least; it and a checkpoint's due count each segment at its own length, the reviewer's finding.
    The flush's reading is the measurer's.
    **Read (2026-12-11, #413 at f0c509f, the writer's; the reading the measurer's).** Written before any code:
    6 or 7 makings in the 480 flushes of the reply appended to where there were 97, and a flush about 1.1 ms
    less. The count: 5 makings, and 13 syncs of the directory in the whole run where master has 198; the 1 MiB
    segments were each sealed with room unused, so 97 of them held less than 97 MiB. Two sittings on a machine
    another session was running tests on (load 9 to 174) gave the direction and no figure. **Read quiet** at
    89e9bfc (load 5 to 6), master and W22 by turns: the reply appended to 34.22 and 34.82 ms a flush on master,
    30.94 and 30.83 with W22, 4.1 of LMDB's to 3.75; the reply as the app writes one 2.54 and 2.50 ms to 2.18
    and 2.04. 3.6 ms gone where 1.1 was written. **Why it missed**, a guess and not a reading: the 1.2 ms was
    the making's own samples, the file made and synced; a making is also the directory synced, and each sealed
    segment brought the journal nearer a checkpoint's due.
  - **W23. The tree built twice a commit: 1.0 ms.** `commit_claimed` builds once counting and once writing.
    Read with W18 in, the counting build given a frame of its own in the copy: 401 of the door's 14,605 samples,
    2.7%, 1.0 ms of a 36.9 ms flush, against 1,135 for the build that writes. It is moves and the allocator: a
    `Vec` of what is below each branch and a copy of each fence, made to be counted and dropped. The rest of
    `commit_claimed` in that sample: `reached` 1.5 ms, the pages put out 1.7, the space's release 0.8, `leaves`
    0.6. Not written yet: what the count would cost if a branch untouched below were counted from its page.
  - **W24. A branch read into a node copies every separator out of its page.** Found by W20's count: about 216
    asks of a key's size in an ordinary reply flush, two branches of the links and one of the rows, each child's
    separator a `Vec` of its own (`Node::Branch(Rc<Vec<(Bytes, Node)>>, _)`). Either the separators
    of a branch in one buffer, or a short one held in its entry.
    **Built (2026-12-12, by the measurer).** The first: a branch's separators are read whole, one after another,
    into one buffer, and an entry's is a range of it (`Sep`, that or its own bytes). Written before the change:
    an ordinary reply flush under 290 asks in release where it asked 450 to 473, and 0.8 ms a flush less. The
    count test was given 290 first and failed at 466. **Read: 290 to 313 asks**, 160 fewer where 216 were
    written, some asks of that size not being separators; a flush that folds 2,229 to 2,238 from 2,455 to 2,464;
    a large value put whole 140 to 154 from 191 to 205. The bytes asked rose by some 30,000 a flush, the buffer
    being sized to what the keys can be. **Read quiet for time** (load 3 to 6), by turns with master: master
    32.40 and 33.56 ms a flush of the reply appended to, with it 32.97 and 33.46. **No time, where 0.8 ms was
    written. Why it missed:** the figure was written from the count and not from a sample: 160 asks of a key's
    size are some tens of microseconds, and the profile that named the allocator's 2.9 ms did not say these
    were of it. So an ask's count is not its time, and a piece's time is written from samples under the frame
    it changes from here on. Mutants, five: a separator copied out for its entry again, failing two counts in
    both builds; every separator beginning where the first does, one read without its prefix, and a long one
    read without its rest, each failing four of `account`; and **a branch's separators out of order let
    through, which passed the kernel's whole `all` (544)**: no case held it, as none held a leaf's before W19.
    `tree::load::tests::a_put_under_a_branch_whose_separators_are_out_of_order_is_refused` holds it now, a
    root the load wrote with one separator made zeros and sealed again, planted, and a put under it refused.
  - **W25. The pages a write still has, inserted into a set one at a time.** Found by the first sample of
    the rows at the whole shape (run 48945141789, a runner, master with W20, each row alone for 75 seconds):
    in the reply appended to, of the door's 16,800 samples that are not a sync, `reached`'s insert into
    `Had.kept`, a `BTreeSet`, is 1,245 and `leaves`, which asks it for each child of a branch it read, 1,339;
    on a desk at a tenth of the shape the two are 541 of 10,578. A page a branch in memory still has as a page
    is inserted when it is met, some fifty to a branch. **Built (2026-12-12, by the measurer):** pushed as met,
    sorted once all are, and asked by a search (`Had::keeps`). Written before the change, from those samples:
    0.8 ms a flush of the reply appended to on a desk, and an ordinary reply flush under 297 asks in release
    where it asked 288 to 310. The count test was given 296 first and failed at 304. **Read: 268 to 290
    asks**; a flush that folds 2,196 to 2,204 from 2,226 to 2,234. **Read for time**, by turns with master,
    four each (load 5 to 21, the first pair after the mutants' run): master 31.19, 31.73, 31.90 and 30.19 ms a
    flush, with it 31.30, 30.14, 29.83 and 29.89; 1.0 ms at the mean where 0.8 was written, and the reply as
    the app writes one 2.10 ms to 2.00. Mutants, three, each failing four of `account` in the kernel's `all`:
    the pages kept not sorted, no page kept, every page kept.
  - **W26. A store holds what it laid to its structure again.** Found by a sample of master with W25 (a desk, a
    tenth of the shape, the reply appended to): of the door's 8,838 samples that are not a sync, 1,335 are under
    `Tx::get > believed` on leaves the commit before wrote: the copy out of the file 367, its sum 338, and
    `believe_leaf` 630, the pass over every cell that holds a page to its structure. The writer had summed those
    bytes and laid them itself. **Built (2026-12-12, by the measurer; ruled in by the kernel's writer, the pass
    alone, with its conditions):** as a build's pages are written the store notes, of each leaf and branch laid,
    the checksum and the stamp it carries, in a bit beside what it believes of the page; nothing is believed by
    it, the file is read and summed as before, and where the page carries both the pass is spared. A build with
    checks makes the pass at the write. What is given up, and the case that says so, are in design.md (Header)
    and `crates/checks/tests/laid.rs`: 600 leaves and branches forged beneath the store to their checksum and
    stamp, read every way without a panic.
    Written before the change: a get after a commit holds no structure again, where it held each page read, and
    0.9 ms a flush less of the reply appended to on a desk, `believe_leaf`'s 390 of 12,609 samples. The count
    test (`held.rs`) failed first at 26 pages held. **Read: none held, 26 spared.** In `counted.rs` a put holds 0
    pages where it held 1, a reply flush 0 where 2, a flush that folds 0 where 4; asks in release as they were.
    **Read for time**, by turns with master, three each, load 7 to 14: master 29.34, 32.07 and 30.38 ms a flush,
    with it 28.57, 28.30 and 27.71: **2.4 ms less at the mean where 0.9 was written.** Missed by 2.7 times, and
    why: the figure was the pass under a get alone. A leaf loaded to be changed and not read first is walked
    twice, the second to hold it (W19), and is walked once now (`left.rs`), and a branch's pass is spared as a
    leaf's is; neither was in the 390. The load was not quiet, so 2.4 is no closer than a millisecond. The
    reply as the app writes one: 2.02 to 1.98 ms, nothing.
    Mutants, ten, nine failing a case: a note matched without the stamp; without the sum; a note set from a
    read; a build with checks that skips the pass at the write; a laid page believed before the file is summed;
    a reading store noting what it is told (it survived until a case was written for it); a page written again
    keeping its note; a value's page noted as a leaf is; the store told before the writes and not after. **One
    survives: the store told before the writes as well as after.** A write forgets what is believed of its
    pages, so a note set early is gone when the page is written, and one set on a page never written matches
    nothing in the file. Left: the sum and the copy, 705 samples, the owner's to decide (plan.md, Owed).
  Those five written are 8.6 ms of 33.5: 24.9 ms, 3.0 of LMDB's, with the 11.7 not yet gone into.
- **W16. A row that asks for no sync pays for a checkpoint's three syncs.** *Read since, by turns on one
  runner (below, 2026-12-12): neither the bound nor a thread aside moves a row that asks for no sync; what
  follows is as it was written before those readings, and the journal's second sync is what of it stays
  unread.* 14.8% of the door's time in the
  unsynced reply is under `Hold::checkpoint_if`: the data file synced (8.8%), and two syncs of the journal, one
  by `Hold::synced` (4.0%) and one by `Journal::sync` under the sync lock (1.9%). The door syncs at a checkpoint
  whether or not anyone waits for a commit, where LMDB opened `MDB_NOSYNC` never syncs. That the door does it is
  the design: one meaning of durable, and a journal cut only behind a synced data file. What is not decided is
  how often, how much journal a checkpoint waits for (the larger of `BACKPRESSURE` and a quarter of the data
  file, `Hold::wants_checkpoint`), and whether a checkpoint needs both of its syncs of the journal. A checkpoint
  at twice the bound would at best halve the 14.8%.
  **Counted** (the same copy printing each sync and each forced checkpoint, 480 flushes of each reply, loaded,
  which moves no count): the reply appended to forces 124 checkpoints, one in 3.9 flushes, and makes 97
  segments of 1 MiB, one in 4.9 flushes, 207 KiB of journal a flush. Its 566 syncs of a file are 124 of the data
  file at 20 ms each, 248 of the journal at a checkpoint and 194 at a segment made, at 4 ms each; and 97 of the
  directory. The reply as the app writes one forces 8 in 480. **It is not the journal that forces them:** 0.8
  MiB of journal lies between two, against a bound of 33 MiB at this shape. It is the pages waiting, the other
  half of the rule: a flush leaves some 2,300 pages of 4 KiB to be given out again, 9 MiB, and four flushes pass
  a quarter of a data file of 134 MiB. So the share is this shape's: at the whole shape the file is ten times
  this and a flush frees the same, one checkpoint in some 35 flushes where this reads one in 3.9, and what a
  checkpoint costs there is the runner's to say. **Sampled again (2026-12-12, master with W20, W24 and W21's
  first part, 30 seconds, quiet):** of the door's 16,897 samples in the reply appended to, 6,319 are `fcntl`
  under a sync, 37%: 5,414 under `checkpoint_if` and 905 under a segment made (W22, not yet merged). Nothing
  else is over 6%: moves 5.8%, keys compared 4.2%, a page's sum 3.8%, Blake3 3.2%, `pwrite` 3.0%,
  `believe_leaf` 2.9%. **And with the bound ten times larger**, in a scratch copy and reversed after: the
  reply appended to 23.56 ms a flush where master read 32.40 and 33.56 in the sitting before, 2.9 of LMDB's
  from 4.1, and the reply as the app writes one 1.65 ms from 2.38, 3.5 from 5.1; the data file ended at 155 MB
  where it ends at 134. So at this shape a checkpoint's syncs are the largest thing between the door and LMDB
  in both replies, larger than every piece W17 to W24 together took, and the 4.1 read on a desk is a third
  this shape's. Whether the whole shape pays it is not known: a reading on a runner that prints the door's
  syncs and the time in them for each row is running (run 48934294031, branch `scratch/sync-shares`, never to
  merge). What W16 decides is then whether pages waiting should force a
  checkpoint at a quarter of the file where the file is small, and the journal's second sync. On a virtual machine whose disk is its host's to flush the share is not this
  one, and the runner's rows carry it.
  **Read on runners, each by turns on one machine (2026-12-12).** Two runners are two machines: every figure
  here that compares is from one run, the thing compared between two turns of what it is compared with, and
  what was read across two runs before is taken back where it differs. Each is a scratch branch, never to merge.
  - **The bound is no lever** (run 48960963401; the page bound as it is, at one and a half, as it is). In the
    reply appended to, nothing synced: 82, 46 and 82 syncs of the data file, the door's syncs 175.3, 163.2 and
    161.4 s, the door's medians 42.33, 41.34 and 38.73 s; the file 18% longer at one and a half. Half the
    checkpoints, the same time in them. What two runs had said, a larger bound worse (6.52 to 8.8 of LMDB's),
    was the machines. At twice and three times the bound each sync read seven times the cost, on one run each
    and no machine of its own to compare with: unread by turns. The arithmetic of where the bound stops
    forcing a checkpoint at all is the kernel's writer's: with the bound k quarters of the file, pages wait to
    kL/(4 − k) and the file comes to 4L/(4 − k), so k of 4 or more never checkpoints by pages and the hold on
    the file's length allows about 1.6.
  - **A page of 16 KiB does not move the replies** (run 48957790022; 4, 16 and 4 KiB; #422 has it whole). With
    the door's syncs taken out, six replies appended to take 81, 89 and 68 s, and the reply as the app writes
    one 5.1, 5.7 and 7.7 s: inside the spread of the two turns at 4 KiB. The step is under both, 2.87 ms against
    5.40 and 3.48. The same row's syncs of the data file are 156 in 109.6 s against 82 in 128.6 and 106.3: twice
    the checkpoints, the same time. The file is 21% longer. What one run against another had said, 16 KiB
    cheaper with the syncs out, was the machines.
  - **What a sync of the data file costs is how the pages written lie, on macOS and on Linux** (runs
    48978044115, 48981569402 and 48985545874; a probe and no kernel: N pages of 4 KiB written to a file of 1.3
    or 4 GB and the file synced, seven rounds). After 10,000 pages lying one to a piece, two, three, and four
    to an aligned 16 KiB stretch, the sync's median is 964, 427, 309 and 214 ms on macOS and 386, 223, 206 and
    181 on Linux: on macOS it goes as the count of pieces, on Linux most of it is had at two. A run of
    thousands is no better than pieces of four by more than a tenth, writes and sync together. Where each arm
    writes to stretches of its own that nothing has brought in (48985545874), the writes pay as well: on macOS
    2,221 ms scattered, 579 four to a stretch, 1,049 four lying over two stretches, and 18 where the same bytes
    go as one write of a whole stretch, which brings nothing in. In the first two runs every arm wrote to the
    same stretches in one order, so the first arm paid to bring them in and the writes of those runs are not to
    be read across arms; the syncs are. Three predictions of the measurer's missed here: that the gain was
    Apple silicon's alone, that a placement need only gather and not align, and that the writes cold would lie
    within a fifth of each other.
  - **The door's pages between two checkpoints lie 3.7 to 3.9 to a run already** (run 48981515148; master, the
    kernel's writer's cursor `scratch/placement-cursor` ce3d94f, master; the count taken at the system's write
    and read out at each sync of the data file). A checkpoint in the reply appended to covers about 41,500
    pages, each written once: a page freed waits for the checkpoint before the newest, so none is taken
    again between two. Master 3.87 pages a run and 1.70 times the fewest 16 KiB stretches that would hold
    them; the cursor 5.17 and 1.52, the file 1.3% longer. The syncs of the data file in that row: 43.8, 38.0
    and 51.4 s; the medians 13.91, 14.44 and 15.01 s. So the cursor takes a fifth off the syncs and no row
    moves past the turns' spread. A harness on a desk had read 2.4 a run and 36 pages written round and round
    over 64 flushes (`counted.rs`'s reply, a `Hold` alone): there nothing holds a freed page back, and it is
    not the door. **W27, the placement, is a written reason and not yet a piece:** runs of whole aligned
    stretches laid by one commit in one call would take the sync toward the fourth arm's figure, about six
    tenths of today's, a fifth or less of a row, under the turns' spread while the sync is on the writer's
    path.
  - **The checkpoint taken by a thread aside is not faster with nothing synced, and is twice as fast made
    durable in the reply appended to** (run 48969449352; by the writer, aside as `scratch/checkpoint-aside`
    f855bc0 has it, by the writer). The door's medians, nothing synced: the step 4.27, 4.87 and 4.57 ms; the
    reply as the app writes one 2.51, 2.80 and 2.28 s; the reply appended to 33.41, 40.36 and 25.83 s. Made
    durable: 4.54, 6.25 and 5.82 ms; 3.71, 4.24 and 2.68 s; 61.71, 26.87 and 51.62 s. Aside, the thread's syncs
    in the appended row took 233.5 s where the writer's took 106.1 and 100.6; the writer took no checkpoint
    of 153; and the file grew 16%, to 1.547 GB, and stood there. A run before it on a machine of its own
    (48960418301) had read every unsynced row a third better, and that was the machines: reported as a gain,
    and taken back. Three predictions missed: the appended row faster by a fifth (slower than both), the
    durable rows within a tenth (half), a quarter of the checkpoints still the writer's (none).
  - **Why, by a sample of the writer's thread alone** (run 48969468465): aside, the writer is in `ftruncate`
    for 59%, 54% and 44% of the samples under the measure's call into the door, on the writer's thread alone
    (64%, 60% and 50% by the kernel's writer's sum, of the door's own with LMDB's taken out), in the reply as
    the app writes one, the reply appended to and the step, under `Store::room_for`, and in `pwrite` for 14 to 22% where it was 6 to 7. The file is grown 64 pages at a
    time, and a grow beside a sync of the same file waits the sync out.
  - **And with the grows taken away the row does not move: the writer is paced by the sync whatever it waits
    in** (run 48979594507; four turns: aside, aside with the file grown by a thirty-second of itself at the
    least, aside with the kernel's writer's `scratch/aside-no-churn` ebde3c3, aside). Counted first: the
    checkpoint cuts nothing, in any row of any turn, so the grows are the file's own growth and not a tail cut
    and grown back, which both sessions had supposed; aside the reply appended to grows the file 853 and 830
    times, and with either change 8 and 15. The reply appended to, nothing synced: 23.38, 25.77, 26.45 and
    32.75 s at the median, 5.89, 5.48, 5.74 and 6.03 of LMDB's; its wall 201, 194, 199 and 257 s and the
    thread's syncs in it 155, 148, 156 and 203 s, the wall the syncs and 43 to 54 s more in every turn. The
    reply as the app writes one: 2.37, 1.84, 1.38 and 2.70 s, both changes under both asides. The step:
    nothing. Made durable the reply appended to is 0.30, 0.29, 0.42 and 0.36 of LMDB's, where by the writer it
    read 0.62 and 0.49. The file after the rows is 1.554, 1.755, 1.734 and 1.551 GB: grown ahead it is 13%
    longer again, and in those two turns the writer took 6 and 5 checkpoints itself at twice the bound.
    Predictions: the grows a fiftieth, held; the appended row a quarter faster (the measurer) or 5.5 to 9 s
    (the kernel's writer), missed; the file within a twentieth, missed; pages grown within a tenth of pages
    cut, wrong, nothing being cut. **So a thread does not take the checkpoint's sync off the path of a writer
    that asks for none: it changes what the writer waits in.** What a thread buys is the row made durable.
    For the rows that ask for no sync what is left is what the sync costs, which is W27's reason: fewer pages
    written between two checkpoints, or the same pages laid in whole stretches.
  - **Master with W25 and W26** (run 48972045459, a slow runner, LMDB's step 2.67 ms): the three rows that ask
    for no sync at 2.28, 8.15 and 5.93 of LMDB's and the three made durable at 0.62, 0.65 and 0.65.
    `speed.step-and-reply` is not held and no record is written; the rows that keep it are those three.
  - **Found and unowned, the load's:** a load commit writes its own pages many times over as it builds. In one
    window between two checkpoints of the load (run 48990654608), values 2,284,331 page writes on 64,582
    pages, 35 each; leaves 496,212 on 50,234; branches 305,017 on 47,577. No row is a load. The window that
    covers the step rows shows 13.5 writes a page and is the load's too: the measure syncs the journal after the
    load and not the data file, so the load's last three commits fall in it, 1,065,450 of its 1,086,154 page
    writes (run 48994522563). The steps' own commits write 17,599 pages, each once, as the replies' do.
  - **Young pages, a trial, by turns on one runner** (run 49003964676, 2026-12-12: master, master with
    `scratch/young-pages` 566c7e0 applied, master; a trial with known holes, #427, never to merge). A page born and
    let go since the newest checkpoint waits for the readers alone. The door's time and, in brackets, of LMDB's, in
    the order the turns ran:

    | row | master | young | master |
    | --- | --- | --- | --- |
    | step, nothing synced | 3.12 ms (1.87) | 1.91 ms (0.99) | 3.90 ms (2.06) |
    | step, made durable | 2.61 ms (0.56) | 3.17 ms (0.68) | 2.75 ms (0.44) |
    | the app's reply, nothing synced | 1.59 s (7.31) | 632 ms (3.05) | 2.27 s (10.65) |
    | the app's reply, made durable | 4.32 s (0.69) | 956 ms (0.27) | 3.20 s (0.55) |
    | the reply appended to, nothing synced | 24.99 s (6.17) | 10.12 s (3.66) | 37.13 s (6.77) |
    | the reply appended to, made durable | 43.61 s (0.55) | 9.48 s (0.48) | 48.86 s (0.60) |

    In the reply appended to with nothing synced, the data file's checkpoints were 82, 2 and 82 and their sync time
    91.5 s, 3.5 s and 138.2 s. In the one window that lies whole in that row on the young turn, 901 commits wrote
    1,188,288 pages, 1,319 a commit as on master, onto 46,109 pages, 51 a commit where master writes each page once.
    The file was 1.417 GB against 1.338 to 1.346. What took the two checkpoints was not printed: a quarter of the
    file is 354 MB, which at 901 commits is 393 KB of journal a commit, so the journal's bound, inferred.
    **Predicted against read**, for the reply appended to with nothing synced. Checkpoints under 10: 2. Sync time
    under a fifth: a twenty-sixth to a thirty-ninth. The median 8 to 15 s (the kernel's writer): 10.12 s. The median
    11 to 16 s and 2.5 to 3.5 of LMDB's (the measurer): under by time and over by ratio, LMDB having run 2.76 s on
    that turn against 4.05 and 5.48. **Missed by both:** pages a window under 5,000, read 46,109 and 61,065; the
    pages a commit fell as meant and the window came to thirty times as long, which neither prediction carried.
    **Missed by the measurer:** the app's reply with nothing synced at 0.7 to 0.9 of LMDB's, read 3.05: its
    checkpoints were about two thirds of what it had over LMDB, not all, and the rest has one checkpoint in the
    whole row. **Missed by the measurer:** the rows made durable within a tenth, read a quarter to a fifth of
    master's time: they paid the same checkpoints of the data file, 83 to 4 in the reply appended to, and were
    predicted as if they paid the journal's syncs alone. **Not predicted:** the step with nothing synced, at LMDB's.
    The step made durable read slower on the young turn, 3.17 ms against 2.61 and 2.75, which one turn does not
    settle.
    **LMDB's own rows made durable ran faster on the young turn**: 19.55 s against 79.07 and 80.78 in the reply
    appended to, 3.53 s against 6.22 and 5.81 in the app's, on one runner. The measure times the two commit by
    commit in one process on one disk, and turns the order about at each flush (`Both::timed`: LMDB first at an even
    flush, the door first at an odd one). So LMDB's sync at an odd flush comes after two commits of the door's, and
    at an even one after none, and it may carry what the door left for the system to write back. If it does, LMDB's
    flushes made durable are slower at the odd than at the even, on master more than on the young turn; a ratio of a
    row made durable is not to be compared across these turns, the door's times are; and the ratios taken on master
    flatter the door. Written before the probe (run 49020490462: plain, LMDB with every file of the door's synced
    before each of its commits, the door with LMDB's synced before each of its own, plain; master's door): LMDB's
    reply appended to made durable 15 to 30 s apart against 70 to 90 plain, the app's 3 to 4.5 s against 5.5 to 6.5.
    **Read, and it is not that.** LMDB's reply appended to, made durable: 100.02 s, 89.40 s apart, 95.58 s and 66.78
    s; the app's 7.26 s, 5.65 s apart, 6.87 s and 6.66 s. With nothing of the door's left to write back, LMDB's sync
    is as slow: it does not carry the door's pages. **Missed, and why:** the prediction took the young turn's 19.55
    s to be LMDB's sync without the door's pages in it, and the probe took the pages out and left the door writing
    them, a million page writes a window to the one disk, in the same seconds. What is left to try is that load
    itself: if it slows a sync on the disk whoever asks for it, the young turn had little of it, 46,109 pages a
    window for the system to write back where master leaves about 1.19 million. The probe for it is LMDB's rows with
    the door loaded and then doing nothing (run 49045771492, by turns with both; written before it: 15 to 30 s for
    LMDB's reply appended to made durable where 65 to 100 with the door beside it, at two in three; read below). **Not
    predicted:** on the turn that synced the door's files before each of LMDB's commits the door's own rows fell,
    17.00 s and 21.65 s in the reply appended to where 28.31 and 46.47, 22.29 and 41.18: the probe's sync did the
    door's write-back off the clock and its checkpoints found little to write. That is the probe's and no reading of
    the door, though it says again what the checkpoints' sync is of those rows.
    **LMDB alone, and it is the door** (run 49045771492: both, LMDB with the door loaded, synced whole and then
    doing nothing, both, LMDB alone again; master's door). LMDB's time in the order the turns ran:

    | LMDB's row | both | alone | both | alone |
    | --- | --- | --- | --- | --- |
    | step, nothing synced | 3.01 ms | 1.54 ms | 2.80 ms | 2.57 ms |
    | step, made durable | 12.11 ms | 5.90 ms | 12.80 ms | 11.08 ms |
    | the app's reply, nothing synced | 370 ms | 162 ms | 440 ms | 248 ms |
    | the app's reply, made durable | 6.48 s | 2.04 s | 8.39 s | 5.01 s |
    | the reply appended to, nothing synced | 3.32 s | 3.16 s | 6.76 s | 3.26 s |
    | the reply appended to, made durable | 100.27 s | 21.27 s | 76.89 s | 26.48 s |

    **Predicted against read.** Written before the run, in the paragraph above and to the kernel's writer: the reply
    appended to made durable 15 to 30 s alone where 65 to 100 with the door beside it. Held on both turns. **Not
    predicted where a reader can check it:** the other rows. The measurer's own notes before the run, which no
    commit or message carries, had the app's reply made durable at 2.5 to 4.5 s, read 2.04 and 5.01, faster alone on
    both turns; and the rows that ask for no sync within the turns with both, which missed, LMDB being faster alone
    there too, the app's reply by about two: the door's load was taken to reach LMDB through its sync alone, and it
    reaches a row that asks for none. So master's door beside it makes LMDB's reply appended to made durable 2.9 to
    4.7 times as long, and every ratio of that row taken with master's door flattered the door by as much: the
    door's 56.78 and 46.42 s here are 1.8 to 2.7 of LMDB's alone, where the measure says 0.57 and 0.60, and so of
    the 0.55 to 0.65 this track has for master.
    **The young door** (C5, run 49044518189) writes 46,000 pages a window where master's writes 1.19 million, and
    LMDB beside it ran its reply appended to made durable in 80.24 and 20.86 s, and in 19.55 s in the trial: two
    turns of three at its time alone, as the load says, and one not, which is not explained. The door's 11.94 and
    9.63 s are under LMDB's alone, 21 to 26 s, as its rows made durable for the app's reply (916 and 865 ms against
    2.04 and 5.01 s) and the step (2.73 and 1.84 ms against 5.90 and 11.08) are, across two runs, which is as far as
    that goes. Said wrongly by the measurer after that run and before this one: that LMDB's rows made durable move
    with the turn and not with the door.
    **So the measure is the finding, and a piece (the measurer's, `crates/measure`, not built):** it times the two
    commit by commit in one process on one disk, and each one's write-back and checkpoints fall in the other's time.
    What it owes: each store's rows timed in a pass of its own, the other loaded and idle and synced whole first, on
    one runner in one run; and the door alone, which this probe did not take, the plans being made by LMDB's side.
    Until then a row made durable is reported by the door's own time, and beside LMDB's alone where one was taken.
    `speed.step-and-reply` is not moved by it: the rows that keep it open ask for no sync, and with the young door
    they are 1.06 to 1.12, 2.81 to 3.04 and 3.02 to 3.08 of LMDB's on the same turns; beside master's door LMDB was
    slower in those rows too, so a ratio taken with a door beside it is if anything kind to the door.
  - **A reply's flush before a checkpoint, counted** (`crates/sys/tests/counted.rs`, with #428). The count test of
    the app's flush takes no checkpoint, so until #428 it held a state no database is in for long, every page given
    out again the commit after it was let go. With every commit held until a checkpoint is published before the
    newest, a flush lays its pages past the end in two writes where it made four to nine, and what waits only grows:
    a flush is ten pages, or nine and the chain's whole, written again `w + 1` flushes after a whole of `w` pages
    (C3's rule, read here flush by flush: 11 pages at flushes 3, 6 and 9, 15 by flush 61). The test holds that law,
    and three mutants of the rule fail it: the whole written a commit late, a commit early, and never. In a build
    with checks what a flush asks for rises by 21 asks and about 2,500 bytes a flush, the checks comparing the space
    whole at every commit. **With young pages (#433)** that law is gone with what made it: a flush lays its pages
    where the flush before let its own go, in four to seven writes, the file no longer for it but at a fold, five
    pages at the most, and no settled flush writes the whole again; what it asks for is back in the ranges it had
    before #428. **The flush with checkpoints behind it is counted too**
    (`a_reply_flush_with_checkpoints_behind_it_makes_the_file_no_longer`): one taken before every eighth flush, and
    again before every fifth, over 96 flushes. Written before the run: the file ten pages longer after each of the
    first two checkpoints and no longer after the third. Read: nine or ten and one after each of the first two, five
    at the first fold and one or two after it, 26 or 27 pages in all and none in the last 32 flushes. A flush's
    pages lie in more runs there and it asks up to 318 times where 290. Four mutants of the rule, each failing:
    nothing young, and the chain before not young, fail both tests; nothing young once a checkpoint is fails the
    second alone, the file 155 pages longer; every page young whatever checkpoint has it, the unsafe one, fails the
    second alone, at the flush after the first checkpoint, which then lays nothing past the end.
- **The other 2.1% of syncs is a journal segment made** (`journal::make` under `Journal::ready`): the new
  segment synced, and its directory. A reply appended to fills segments quickly, its text and its index values
  being journaled at every flush. It has no piece yet: how large a segment is decides how often.

In the order, both went ahead of W13 and W14 for the reply rows: W16 was 14.8% and a decision of the design
before it is code; W15 was 12% and code alone, so it was built first. W16's two pieces are read since and
neither is built: its place in the order is the kernel's writer's to write again.

### W35 and W36. A leaf laid in memory is not summed, and a write is weighed only when it could be past its bound

**2026-12-13, by the measurer.** Two small pieces from the profiles of the three rows with nothing synced, in one
pull request, each with its case written first and seen to fail.

**W35.** `Buffer::lay_keeping` sealed the page it lays with the format's sum by tables, some 2 µs of a 4 KiB page:
38 of a step's 9,466 samples. A commit writes a copy of the page under its own stamp and sums that by the
system's, and a change made where the page lies leaves the first sum stale, so nothing read it. The page's header
is written and no sum is taken. **Written before it:** a unit test that a page laid in memory says no sum, failing
with one; a step 0.4 parts in 100 shorter and a reply as the app writes one 0.1, which no timing will tell from
none. **Read:** the test holds. The mutant is the line as it was.

**W36.** To hold a write to its bound it is weighed: a walk of everything it has in memory. It was weighed each
time an eighth of the bound had been brought in since the time before, by a count of what was brought that was
the store's and not the write's. So a write far under its bound was walked again and again, and a write that
began was walked for what the writes before it and their commits had brought. The walk is 2.2 parts in 100 of a
reply as the app writes one (389 of 17,971 samples) and 1.8 of a reply appended to (338 of 18,619), nearly all of
it in the flushes that fold; a step never brings an eighth of the bound and has none.

- What a write has is no more than it had when it was last weighed and what has been brought since. While those
  two do not come to more than the bound it is not past it, and is not walked.
- A write that begins has nothing. One gone back to a mark has what it had at the mark, and is weighed at its next
  look. A spill made leaves its trees as pages, and it is weighed again there, a step for each tree.
- That holds only if every byte a write comes to have in memory is counted where it is brought, and five places
  were not: a leaf made for a tree that has none, a way down made under a branch everything was cut out of, a leaf
  held as bytes turned into rows by a change and by a cut (whole keys, where a page has what they share once), and
  a row of a leaf held as rows whose value is more in memory than it was.
- A build with checks walks wherever a walk is left out, and stops a write that has more than it was last weighed
  at and has brought since: as often as every build walked before.

**Written before it** (`890b783`, three cases failing over a tree of 20,000 rows and a bound of 64 pages,
`crates/kernel/tests/weighed.rs`, by `Db::weighings`): twenty writes of ten pages after one that was weighed are
not weighed at all; a write of a hundred leaves is first weighed with 56 pages in memory or more, where it was at
its first put with none; two hundred leaves are weighed 6 times at the most where it was 25; forty leaves never,
where it was 8. A reply as the app writes one 2.2 parts in 100 shorter and a reply appended to 1.8, give or take
0.7 each, if no flush brings more than the bound; a step no change.

**Read:** the three cases hold: two hundred leaves are weighed 5 times, first with 62 pages in memory, and the
write has 70 at the most under a bound of 64.

**Read in cycles and instructions, the two pieces together** (2026-12-14: five builds loaded at once and timed
by turns, each block kept with the instructions retired and the cycles its side ran; these two against the build
before them, which has W32, W33 and W34; the run is described under W32 and W33):

| Row | Read of | Before, median | With W35 and W36 | Time shorter by, in 100 | Instructions fewer | Cycles fewer | Written before |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A step, nothing synced | 15,360 steps a side | 702.9 µs | 704.8 µs | Not told from none: 0.5 longer by pairs, give or take 0.5 | None, within 0.1 | 0.5 | 0.4 shorter, by W35 alone |
| A reply as the app writes one | 50 replies a side | 444.92 ms | 434.39 ms | 2.4 by the medians; 1.7 block against block | 1.2 | 1.4 | 2.2, give or take 0.7 |
| A reply appended to | 20 replies a side | 7.990 s | 7.799 s | 2.4 by the medians; 1.5 by pairs, give or take 0.5 | 1.2 | 1.7 | 1.8, give or take 0.7 |
| The load | Once a side | 1,289 s | 1,279 s | Five loading at once | 0.4 | 0.7 | Not written |

- **Within what was written, as far as one process of each build can say.** Processes of one program differ by
  half a part to a part in cycles on a row (three of each, at the small shape, read after this run), so 1.4
  where 1.5 to 2.9 was written is not a miss that can be read, and 1.7 is inside its range.
- **The step is the sum a laid leaf no longer takes**, half a part in cycles where 0.4 was written; a step is
  never weighed, before or after.

**Found on the way: the bound was not held.** Three of the five cases written for the places that were not
counted fail on master too, which weighed at every eighth of what was counted and so never saw what was not. Two
hundred trees made in one write, a row each, are 200 pages in memory under a bound of 64, and the write never
spills. A hundred trees cut empty by a range and put into come to 79 pages, where 75 is the most the bound, its
eighth and one operation allow. Forty values in pages of their own appended to in a leaf held as rows never spill
under a bound of 8.

**Mutants, fifteen by hand, all failing a case of `weighed`:** a write beginning with what was brought before it,
and with the weight of the one before it; what was brought since left out of what it could have; weighed at every
eighth whatever it could have, and never; a spill made leaving the weight it had before; its weight forgotten
once it is weighed, and weighed as having nothing; what was brought kept over a weighing; gone back to a mark
keeping its weight; and each of the five places not brought. The way down lived until its case cut by a range
from the key of no bytes: a range with no bounds takes the root away and makes no way down.

### W14. A branch written again gathers its children once

A finding for the kernel's writer. `Builder::write_below` builds `below` with no capacity and extends it a child
at a time, and for a child that is a page not changed `write_out` returns a new vector of one entry holding a copy
of its key. For a branch of a hundred children of which one changed that is a hundred vectors of one, a hundred
keys copied and a vector doubled seven times. **Figures written before it is built**, for the flush that does
not fold, in a release build: asks of more than a page 32 to under 12; bytes asked about 500,000 to under
300,000; asks about 1,500 to under 900, if the copied fences are what the small asks are, which the piece's own
count is to say. The pages written, 10, and the journal's 300 bytes do not move. The test's ranges are what it
changes.

**Built (2026-12-11, by the measurer, the owner having given it the piece that day).** `write_below` makes
`below` with room for every child, and a child that is a page not changed is put into it where it goes, under the
one path that gives the first its fence and moves the interval of what follows an emptied first child. Read, for
the flush that does not fold, in a release build:

| | Before | Written | Read |
| --- | --- | --- | --- |
| Asks | about 1,500 | under 900 | about 1,170: **missed** |
| Bytes asked | about 500,000 | under 300,000 | about 360,000: **missed** |
| Pages written, bytes to the journal | 10, 300 | The same | The same |

**Why both missed:** the figures took every small ask for a copied fence. By line, 338 are, one a child kept,
and those stay: `below` owns its keys, and a key borrowed from the branch is a change to what `write_out`,
`write_branches` and `kept` pass, which is not this piece. 330 more are every row's key gathered when a laid
leaf is written (`laid.rs:284` under `with_placed`) and 175 a leaf turned into rows (`read.rs:69`). A fold: about
3,520 asks for about 820,000 bytes, from 4,040 and a million. The large value put whole moves with it, 380 to
390 asks from about 500. `counted.rs` holds each range.

Mutants, three, against the kernel's whole test binary and the count tests: no room made for the children,
caught by the reply flush's bytes asked; what follows an emptied first child keeps its interval, caught by
`tracked::keys_deleted_one_by_one_are_seen_by_the_stamps`; a page put under its separator and not the fence,
**which survived all 537**, no case having read a branch's first key. A check in a checked build that such a
page's fence is its separator already was wrong, and three cases said so. The case added,
`account::a_branch_begins_at_its_fence_whatever_went_from_under_it`, holds every branch's first key to the
separator its parent has for it, and no key under a root, after every length of rows is deleted from a tree's
front; it catches it. That mutant is of a line master had too (`write_out`'s arm for a page), so the case holds
what was not held before W14.

### Where a step's time goes at W31

Read 2026-12-13 on an M1 Pro, master `dc948ec` (W13, W27 to W31 in), the machine at a load of 7 to 11 of 10 cores
from other work throughout. **The rows, by `speed-step-and-reply`, one reading:**

| Row | The door | LMDB | The door's of LMDB's |
| --- | --- | --- | --- |
| A step of 10 handlers, nothing synced | 615.9 µs | 320.5 µs | 1.92 |
| The same, made durable | 4.92 ms | 8.06 ms | 0.61 |
| A reply as the app writes one, nothing synced | 442.87 ms | 155.90 ms | 2.84 |
| The same, made durable at every flush | 1.43 s | 2.60 s | 0.55 |
| A reply appended to, nothing synced | 8.30 s | 2.96 s | 2.80 |
| The same, made durable at every flush | 10.03 s | 13.66 s | 0.73 |

**Where the time is**, from one side of the paired measure doing each row while `sample` read its stack every
millisecond: 16,000 steps (9,466 samples in the store), 14,000 flushes as the app writes them, 900 flushes of a
reply appended to. Parts in 100 of the row's time in the store:

| | A step | A flush as the app writes it | A flush appended to |
| --- | --- | --- | --- |
| **The commit** | 61.8 | 57.9 | 57.1 |
| Its build (`build`, both of them) | 19.8 | 18.5 | 20.5 |
| of which branches cut and written again (`write_branches`) | 9.3 | | 12.0 |
| of which leaves held as bytes, nearly all their sum | 2.4 | | 3.9 |
| Its pages written (`put_out`; `pwrite` itself 11.2 of a step) | 13.0 | 8.8 | 8.9 |
| What the commit before stopped using made free (`release_young`) | 7.8 | 6.0 | 5.4 |
| What this one stops using found (`leaves`, `reached`, their sorts) | 5.7 | 8.2 | 8.2 |
| Branches settled, and the write's trees dropped | 3.6 | 3.6 and more | 5.9 |
| The journal's record | 3.4 | 3.1 | |
| **The handlers' gets, puts and deletes** | 38.0 | 42.1 | 42.9 |
| A page taken in to be changed (`load_given`) | 11 | | |
| A page not kept read for a get (`Store::page`) | 6.9 | | |
| **Across both:** CRC32C | 7.9 | 6.2 | 6.7 |
| BLAKE3 | 4.8 | 3.7 | 2.0 |
| Filling a buffer with zeros | 3.2 | 2.7 | 2.8 |

A step's CRC32C is 2.1 in its gets, 1.3 in pages taken in, 2.9 in the build, 0.7 reading the space's chain and 0.4
in a leaf laid again by a change, whose sum nothing reads. The last two, 1.1 together, are the format's sum by
tables and not the processor's instruction (found when W32's timing came in under what was written): 6.8 of the 7.9
is the instruction's. The three rows are one shape: a commit of a few dozen
pages, and the same parts in nearly the same shares. So one set of pieces is for all three.

**The load is another matter.** A side's load is some twenty minutes of one core here, and BLAKE3 is 43 to 49
parts in 100 of it: a value too long for a cell is hashed where it is put (`lift`), again where its pages are
written (`spill`), and whole each time it is read back (`spilled`), with nothing believed between reads as a
page's sum is. The kernel's BLAKE3 reads 600 to 780 MB/s on this processor, 25 µs for a value of 18,800 bytes. A
compression function that reads its words by a table and moves none was tried and read the same, 765 MB/s both
ways: the compiler had done it. So what there is to have is in hashing fewer bytes, and then in more than one
chunk at once by the processor's own instructions.

**What LMDB does not pay, and the piece for each**, with what was written of each before it was built, in parts
in 100 of a step:

| Piece | Now | After | By |
| --- | --- | --- | --- |
| Branches held as their page under a write, a child's entry written where it lies (W5's other half) | 19: 9.3 written, about 4.5 taken in, 1.4 copied after a mark, 2.1 settled, 1.5 dropped | About 4 | The measurer, once the kernel's writer's runs piece has landed in `build.rs` |
| CRC32C three words at a step | 6.8 by the instruction, of the 7.9 | 2.4 | W32 |
| The two sums still taken by tables: the space's chain read by the system's sum, and a leaf laid again in memory not summed until the commit seals it | 0.7 and 0.4 | 0.25 and 0 | The first is in `space.rs`, the kernel's writer's; the second the measurer's |
| What a commit stops using found from what the write noted (W6), and nothing sorted | 5.7 | About 1 | The measurer, after the same |
| What waits to be free queued and made free in runs | 7.8, and 0.9 queuing | The kernel's writer's to say | The kernel's writer |
| A page read with no fill before the copy | 1.6 | About 0.9: most of the fill is the buffer's pages touched first, which the copy then pays | Not begun: a count cannot see a fill |
| The entry a key is under found by halving; what waits kept as a number | 0.5 and 1.3 | 0.1 and 0 | W33; the second is in `space.rs` |
| A long value hashed once where it is put, and read back once while kept | None of a step; a third of the load each | | The measurer: a note for the second |

With the first six a step is some 0.67 of itself: 1.29 of LMDB's. What is left then is named and not yet claimed:
`pwrite`, 11 parts, which LMDB pays on pages four times as long; the journal's record, which LMDB has none of;
the leaves' sums and lifts; and a page copied out of the map where LMDB hands a pointer into it. The step is
profiled again as each lands.

**Withdrawn by the profile:** `Kept`'s order searched from its end. It is searched only where a page is kept at a
number that had one, which a step hardly does: `Kept::keep` is 0.6 parts and nearly all of it the table's own.

## The read path

After #251 a point read in a snapshot is about 9.6 µs (LMDB 1.1), a snapshot around each read 87 µs (LMDB 2.1), a
snapshot begun and ended 70 µs (LMDB 1.0), a scan of 100,000 rows 18 ms (LMDB 6.6), and a count holds. The floor
of a point read on this format, with the pages above the leaf kept and the leaf copied, is 0.9 to 1.2 µs.

| Piece | What | Moves |
| --- | --- | --- |
| R1 | A process's readers share one open store | A snapshot's 70 µs, most of it three opens; the sum of a page another reader has summed |
| R2 | The checksum, eight bytes at a step | Landed (#251); on the read path with #256 |
| R3 | A page held to its structure once, when it is believed | 3 to 4 µs of a point read |
| R4 | A snapshot begun with no call to the system | What R1 leaves of the 70 µs |
| R5 | The catalog's root not summed twice or turned into rows at each begin | About 20 µs of a snapshot |
| R6 | A tree found in the catalog once in a snapshot | A catalog lookup at each read |
| R7 | No second copy of a page, and no cache of pages for each reader | About 1 µs of a point read |
| R8 | A scan, a count, a rank and a write's reads walk pages in their bytes | A scan from 18 ms toward 7.5 ms |
| R9 | A scan that allocates nothing for a row | A scan toward 2 to 3 ms |
| R10 | The whole program optimised together | Read after the rest; nothing on the door as it stands |

### W37. A leaf a write changes is copied into memory once, and a page read takes the room of one let go of

**2026-12-14, by the measurer.** Two changes to what reading a page into memory costs beside the copy of it, from
the profiles of the three rows with nothing synced. In a reply as the app writes one, reading pages is 8.6 parts
in 100 (1,542 of 17,971 samples): the sum 3.1, the copy out of the file 2.1, and filling the page's room with
zeros before the copy 1.4. Under a leaf's first change is a second copy of the page, at most 0.8 (147 samples).

- **A leaf the open write reads to change is the write's from there.** The page was shared with what the reader
  keeps, so the write's first change of it copied all of it (`Rc::make_mut` under `Laid::change`): a room asked
  for and 4 KiB copied, for every leaf a write changes. What is kept now lets go of the page as the write takes
  it (`Db::taken_out`), and the change is made where the page lies. The page is one the commit stops using, so
  what was kept of it was read by nothing after: it held one of the 256 places a leaf has until it was pushed out.
- **Not for a commit's own build.** A commit loads the catalog's leaf once to count its pages and once to write
  them, and the second finds it kept. Taken out there, the leaf was copied out of the file once more a commit:
  four cases of `counted.rs` refused that in a trial, and it is taken out only while a write is open.
- **A page read takes the room of the last page let go of.** A page pushed out of what is kept, replaced in it or
  forgotten, that nothing else holds, leaves its room to the next page read (`Kept::room`): no room is asked for
  and none is filled with zeros. The copy out of the file writes all of it or fails
  ([`File::copy_out`](../crates/kernel/src/system.rs)), and a read that fails drops the room. Where none was let
  go of, or it is of another size, room is asked for and filled as before. A build with checks fills the room
  given on with a byte no page is made of.
- **What it costs.** A reader of an earlier commit that reads the leaf again while the write is open copies it
  from the file, without summing it, where it found it kept. And a build with checks copies each leaf a write
  read to change once more: its check of what the write noted of a page against what the page names (W6) read
  what was kept.

**Written before it** (`ac36cb33`, by a count of how often the allocator is asked for a page's room,
`crates/sys/tests/counted.rs`): five hundred leaves got and then put to in one write ask for 500 to 540 rooms,
where they asked for 1,011; six hundred leaves read whole with 256 kept ask for 257 to 280, where they asked for
550. Cycles: a reply as the app writes one 1 to 2.5 parts in 100 fewer, a step 0.3 to 1; and, in `c10a571c`
before the run, a reply appended to 1.5 to 3 fewer, and instructions 0.3 to 1 part fewer for each reply and 0.1
to 0.5 for a step. Time: not told from none on one machine.

**Read:** 510 rooms and 266, in both builds. Five hundred leaves a write is the first to read, put to with no get
before: 500 to 540 as well.

**Read in cycles and instructions** (2026-12-14: five builds loaded at once and timed by turns, each block kept
with the instructions retired and the cycles its side ran; this piece against the build before it, which has W32
to W36; the run is described under W32 and W33):

| Row | Read of | Before, median | With W37 | Time shorter by, in 100 | Instructions fewer | Cycles fewer | Written before |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A step, nothing synced | 15,360 steps a side | 704.8 µs | 696.5 µs | Not told from none: 1.2 by the medians, 0.7 longer by pairs | 0.7 | 1.5 | Instructions 0.1 to 0.5; cycles 0.3 to 1 |
| A reply as the app writes one | 50 replies a side | 434.39 ms | 424.78 ms | 2.2 by the medians; 2.5 block against block | 1.0 | 2.7 | Instructions 0.3 to 1; cycles 1 to 2.5 |
| A reply appended to | 20 replies a side | 7.799 s | 7.569 s | 3.0 by the medians; 3.2 by pairs, give or take 0.3 | 1.25 | 2.7 | Instructions 0.3 to 1; cycles 1.5 to 3 |
| The load | Once a side | 1,279 s | 1,263 s | Five loading at once | 0.4 | 1.3 | Cycles 0.5 to 2 |

- **The cycles are as written, at the top of it or a little over.** One process of each build was read, and
  processes of one program differ by half a part to a part in cycles on a row (three of each, at the small shape,
  read after this run): so 2.7 parts is read, and 2.5 against 2.7 is not.
- **Where the prediction missed: instructions, more than written.** 1.0 to 1.25 parts fewer on the replies where
  0.3 to 1 was written, and 0.7 on a step where 0.1 to 0.5 was. What was weighed was the copy and the filling
  with zeros, which are few instructions for their cycles. What was not weighed is the asking: a room not asked
  for is a call into the allocator and a call to give it back that are not made, some hundreds of instructions a
  page, 500 leaves a large write.

**What is held as it is today moved with it,** each downward, in `counted.rs`: a reply flush asks for some 12,000
bytes fewer and one that folds some 30,000, three rooms and seven; a large value put whole for a room or two
fewer; a commit that writes every leaf for a room fewer a leaf, 1,363 to 1,378 asks where it was 1,415 to 1,445.
The pages copied out of the file are as they were in a build without checks: 9 a reply flush, 12 where it folds,
3 for a large value put. In a build with checks they are 12, 18 and 4, for the check above.

**Mutants, thirteen by hand, all failing a case:** a page another still holds given on, and none given on; a page
pushed out, one replaced and one forgotten each not let go of; room of another size given, room never given, and
room given and kept to give again (`store::room`, a unit test of the room by where it lies); a leaf taken out for
a commit's build too, never taken out, taken out only where no write is open, and each of the two places a write
takes one out left out (`counted.rs`: the second place is reached only by a leaf the write is the first to read,
which is why that case is there).

### R1. A process's readers share one open store

*Protocol.* Writer: the kernel's. The design is written and reviewed, and rule 3 is not settled: the model is
next, and it decides.

**What is wrong.** Each `Hold::read` opens the data file, a `Store` and a map of the lock file, and believes
nothing: three opens, and every page summed again by every reader.

**What to do.** A `Hold` keeps one reading store for an attachment; each reader is a tree over it with pages of
its own. Three rules, each with its reason:

1. **The store's end follows the file.** A read at or past the end measures the file once and raises the end,
   never lowering it. A live reader never meets a cut, because a cut takes only free pages and a page a live
   holder reaches waits and is never free. A read between a cut file's length and the store's end is answered as
   damage is, by rule 2.
2. **Damage poisons only when the reader is live.** The store answers damage without poisoning; the reader's
   check after the read (`Reader::check`) decides: if its slot no longer holds, the answer is expired and nothing
   is poisoned; if it holds, the damage is real. The order is what makes it sound: read, then check.
3. **What the store remembers of a page.** Not settled until the model is reviewed. The design as first written
   remembers a page by its number. The measurer's review holds that by number alone, bytes written at a number
   used again are never summed in a store that lives for days, and proposes that the store keep for each page
   the checksum it summed and spare a read the sum only where that is the checksum the page's parent has; a read
   with no parent is given the root's checksum from the commit's words, or summed every time. The kernel's
   writer takes the proposal. The model has both, each as a rule that can be turned off, and what it shows is
   what is built.

**Before code.** The model (`crates/models/src/shared_store.rs`): one shared store, two readers that start, read,
expire and attach again after a recovery; another process that commits, gives pages out again, grows the file
and cuts it, and whose writes a copy can catch part-way. It must have:

- a cut while an old snapshot is held;
- a read past a cut by an expired reader;
- a page that reads as zeros because it was punched;
- an expiry between the copy and the check;
- a begin that reads the root before its hold is confirmed, and loses;
- a reader of the attachment before still reading after the process has attached again: it poisons nothing of
  the new store and sets no belief in it;
- a page written wrong at a number already believed, its header right and its body not, with the property that
  no read is answered from bytes that were not summed as those bytes: the model run with belief by number and
  with belief by content, each as a rule that can be turned off.

**What closes it.** `cost.snapshot-opens-nothing`, in part: a second snapshot in a process opens no data file.
And a claim of what a read believes, worded from what the model shows and added to the ledger in this piece's
own change with design.md's paragraph on readers, once the model is reviewed: neither is written before it.

**Traps.** The writer's store stays apart: it moves its end under the lock and forgets what it believed of a page
it writes. The belief bits are grown under `&mut self` today; shared by a count of references they need a cell,
and no more, since a door's database is one thread's.

### R3 to R9

Each is a piece of its own, in this order, and none is a protocol. For each: the count that shows it, then the
code.

- **R3.** `Store::page` holds a page to its structure (`Leaf::whole`'s pass over every cell) where it sums it,
  and never again while it is believed. Whatever R1 settles a store remembers of a page, that its structure was
  checked is remembered the same way.
  **Landed** with the count in `crates/kernel/tests/held.rs`: 2,000 keys looked for hold each page once, looked
  for again none, and one row put over holds the pages written again. Read on a real machine, loaded, unrecorded:
  a point read inside one snapshot 2.5 µs against LMDB's 1.4, 1.75 of it, where it was 7.1 against 1.4, 5.15;
  with a snapshot around it 5.3 against 2.4, 2.20, where it was 9.9 against 2.4, 4.16. That is 4.6 µs off a
  point read, where 3 to 4 was written. The scan (3.22) and the count (0.09) do not go this way and are as
  they were.
- **R4.** The process keeps its slots' map and the lock file's words open; a snapshot is a slot marked, the
  number loaded, the root loaded. Closed by `cost.snapshot-opens-nothing`.
  **Landed** (#336, 5be76a9), with the count in `crates/checks/tests/snapshots.rs`: a snapshot after the first
  asks the system for nothing. Read on the runner at 5be76a9 (run 48558166106, the load 0.71 as it began): a point read
  with a snapshot begun and ended around it is 12.8 µs against LMDB's 3.1, 4.06 of it, where it was 37.8 against
  2.5, 15 of it, at da7e5f1. On a real machine, loaded, in one sitting: 120.1 µs against 2.8 before (42.6) and
  9.9 against 2.4 after (4.16). So a snapshot's begin and end is about 3 µs, where it was 30 on the runner and
  110 on the machine. Inside one snapshot the read is unchanged, 9.1 µs against 1.7 (5.32), and so are the scan
  (3.18) and the count (0.07): the read itself is now nearly all of what is left, which is R3 and R7, and of the
  snapshot R5 and R6.
- **R5.** A snapshot's begin sums the catalog's root once and reads the tree it needs from the root's bytes.
  **Landed.** A begin summed the root twice, once as the store read it and once to say its checksum, and turned
  it into rows to say how many trees it names and their entries' hash, lifting every row. A reader's begin
  (`Db::follow_root_to_read`) takes the checksum the page carries, which the store has just summed it to, and
  holds the page to its structure where it lies, once for as long as it is believed (R3's bit, which a page
  summed again that carries what it carried now keeps). A reader's root says no count and no hash; the open
  that verifies and writes from its root (`Unlocked`) follows it as before.
- **R6.** A snapshot keeps each tree's root once it has found it. **Landed**: what a tree handle found under a
  name in one catalog, there or not, it finds again without a search, for sixteen names; another catalog's root
  empties it. The count for both is in `crates/kernel/tests/held.rs`: a begin holds the root once and a second
  begin not again; 150 reads under three names search the catalog three times. Read on a real machine, unrecorded
  (load 4.6 on 10 cores): a point read with a snapshot around it 3.7 µs against LMDB's 2.3, 1.65 of it, where it
  was 5.3 against 2.4, 2.20; inside one snapshot 2.2 against 1.3, 1.68, where it was 2.5 against 1.4, 1.75. A
  snapshot's begin and end are now 1.5 µs where they were 2.8.
- **R7.** `Store::page` copies a page out into a vector and then into a counted slice: one allocation and one
  copy. Whether a reader keeps pages at all above the leaf is decided here: kept for the process and the leaf
  copied (design.md stands), or searched through small copies (design.md's "copied out of the map whole"
  changes). Decide by a reading of both. **Landed, the first way, and the second not built**: the page is copied
  out once, into the slice it is kept in; and the pages a reader kept are left with its process's reading store
  for the next reader, where each snapshot had begun with none and copied every page it reached out of the file
  again. A page kept is used only where it is the child its parent has, as it always was. A commit's root has no
  parent, so what is kept at its number is dropped before each begin reads it: `held.rs` makes commits until a
  root lies at a number an earlier root lay at, and without the drop a reader is answered an earlier commit.
  Two readers at once: the second begins with none. Read on a real machine, unrecorded, twice (load 46 to 77 on
  10 cores, the ratios within one run and the same both times): a point read with a snapshot around it 3.6 µs
  against LMDB's 2.4, 1.47 of it, where it was 1.65; inside one snapshot 2.2 against 1.4, 1.58, where it was
  1.68. The second way is not read: a point read inside one snapshot of a million keys misses what is kept at
  the leaf nearly every time, so what is left there is the leaf's copy out of the file, which is R10's (the map)
  to remove and not a smaller copy's.
- **R8.** `scan`, `count`, `rank` and the reads a write makes walk `Leaf::cells` and `Branch` entries in a page's
  bytes. W5 does this for a write; R8 is the rest.
  - **Written before it was built** (the floor table, #371): a scan asks the allocator twice a row where it asked
    4.03 times, and takes about 1.2 times LMDB's where it took 3.2; a count of 100,000 turns no page into rows
    where it turned 6, asks the allocator nothing where it asked 1,173 times, and stays under LMDB's 0.09.
  - **Read, the counts:** no page turned into rows by a scan, a count, a rank, a select, a sum or a least and
    greatest, in a reader and inside a write, where 6,585 such reads of a tree of 3,000 rows turned 20,456. A
    scan of 10,000 rows asks the allocator 20,017 times where it asked 40,792: a key and a value a row, and 17
    for the list as it grows and the buffer each key is put together in. A count asks nothing, of 100 rows or of
    10,000. A rank asks once, for the key it is asked with as a range's end; a select three times, for what it
    answers. A count or a sum of a range with one end reads one page at each level, and where the end is where a
    leaf begins, no leaf.
  - **The times** beside LMDB are owed: taken with the machine quiet, and written here against 1.2.
  - **How.** A range's ends are searched for in a leaf's cells and a branch's entries as a key is
    (`cells::below`). In a branch, the entries between the two ends are whole in the range by the separators'
    order, so only the first and the last are asked whether they are, and gone into if not. A page a branch in
    memory leads to is told whether its keys begin in the range and whether they end in it: two facts, where it
    was handed the two keys they lie between.
  - **Held by** `crates/kernel/tests/in_place.rs`: every answer against a list of the rows, over 729 ranges of
    every kind of end, keys that go on elsewhere and values that lie elsewhere, forward, backward and limited;
    every row selected by its place and every key got; every key, every key between two and every beginning of
    each as a start and as an end, which is every separator; the pages read at each; and all of it inside a
    write that has changed some leaves. `crates/measure/tests/walks.rs` holds the allocator's counts. 45 mutants
    planted by hand, each caught. One was left at first, the answer of none for a row past a leaf's last, which
    only a leaf of fewer rows than its parent says reaches and no writer writes. It is reached by an operation
    written by hand (the kernel's writer, reading #372): a tree built aside and planted with one added to its
    root's count, the row past its last then asked of a leaf, and of a branch that has no entry it is under.
  - **What is left of a scan's row:** the key and the value copied out, which `scan` answers. R9 and E3 give
    them to a closure where they lie.
- **R11.** A reader keeps its branches apart from its leaves. Counted for the floor table on #365's head,
  a get inside a snapshot over a million rows copied 1.78 pages out of the file where its leaf is one (keys
  drawn at random; 2.06 on keys a fixed stride apart): a reader kept 256 pages in the order they came, and the
  leaves of a tree wider than that pushed its branches out.
  - **Written before it was read:** 1.0 pages a get, and a point read inside a snapshot at 1.45 of LMDB's where
    it was 1.58.
  - **Read, with as many branches kept as leaves (256):** 1.38 pages a get. **The prediction missed, and why:**
    that tree has 407 branches over its 27,884 leaves, more than 256, and I had counted its branches as its
    height and not as its width. A reader's hits among them are then 256 in 407.
  - **Read, with 1,024 branches kept:** 0.99 pages a get and no branch among them, 2.07 allocations a get where
    there were 2.92, 4.2 KB where there were 7.5 KB. A get with a snapshot of its own, 1.99 pages where there
    were 2.78. Beside each other on one loaded machine a get took 1.86 µs where it took 2.23; the figure beside
    LMDB is taken with the machine quiet and is owed.
  - **Landed** with the counts in `crates/kernel/tests/held.rs`: 2,000 gets over a tree of more leaves than are
    kept copy no more than a leaf each, where they copied 2,087 pages; 3,000 over a tree of more branches than
    leaves are kept the same, where they copied 4,274. In `store.rs`: each kind kept to its own bound, the two
    bounds to the page, a branch forgotten, a leaf's number used again for a branch, and what is kept cleared.
    Sixteen mutants planted by hand, each caught.
  - **What is left over the floor:** a tree of more than 1,024 branches, some 70,000 leaves or 270 MiB, where a
    get copies a branch for the share not kept. R13 takes the copy away whatever the width.
- **R12.** A snapshot begun at the commit the reader before it read is that reader's tree, whole. Counted for the
  floor table on #365's head, a snapshot begun and ended copied its root out of the file and asked the allocator
  three times (4.9 KiB), and a get with a snapshot of its own asked it 8.07 times where the same get in a snapshot
  it shares asks 2.07.
  - **Written before it was read:** a begin with nothing committed since copies no page and allocates nothing; a
    get with a snapshot of its own asks the allocator what it asks in one it shares, and takes 2.0 µs on the
    loaded machine where it took 3.4.
  - **Read:** no page and no allocation at a begin; 2.07 allocations a get either way; a snapshot begun and
    ended 0.28 µs where it took 1.19; a get with a snapshot of its own **2.42 µs** where it took 3.58, the same
    minute on the same loaded machine. **The time missed by 0.4 µs, and why:** I had allowed 0.15 µs for a begin
    and an end with nothing to read, and they are 0.28 alone and 0.45 around a get: the clock read, the slot's
    words, and a tree moved in and out of where it is left.
  - **What I had wrong first, found reading the reader's start against it:** that a slot which holds a commit
    keeps that commit's tree whole. It does not, where the commit after was published between the reader's load
    of the number and its slot's holding it. The begin now loads the committed number again once its slot holds
    and takes the tree only if it has not moved (design.md, Where the roots live). No test here can make the
    order that harms, a reader and a writer each stopped between two words; `reclaim.rs` has the move since
    #373, with its guard (`Root::AsHeldWhereNewest`, 4.1 million states, nothing reused read) and without
    (reused pages read in 17 steps).
  - **Built** on `kernel/begin-at-the-same-commit`, with the counts in `crates/kernel/tests/held.rs` (no page
    copied at the same commit; a tree of a commit newer than its slot held is not taken; a tree left before a
    recovery is not taken; a reader's tree knows one commit) and `crates/measure/tests/begins.rs` (the
    allocator asked nothing). `readers.rs`'s every-order test begins two snapshots at once in each reader, so
    both ways of beginning are run; alone, a reader that takes the tree left makes too few calls for an order to
    pass between. And another process commits before each call of a begin in turn: where it commits between the
    begin's two loads of the number, the slot holds the earlier commit and the snapshot is of the later. Eight
    mutants planted by hand, each caught, the second load's among them. What the model holds is not that line
    but that it is enough, and that without it a page is used again under a reader (`reclaim.rs`, #373).
- **R9.** The door's scan gives each row to a closure, or fills one buffer: plan.md already owes reads by
  closure. This changes the door, so its exemplars change with it.
  - **Written before it was built:** E3's count below, no allocation for a row that lies in its leaf and one for
    a value in pages of its own; and the floor table's time, a scan under LMDB's by closure.
  - **Read, the counts** (`crates/measure/tests/walks.rs`): 2,000 gets by closure, half of keys that are there,
    ask the allocator nothing, where each get that finds a row asked once. A scan of 10,000 rows by closure asks
    once, for the buffer each key is put together in, where `scan` asks 20,017 times. A value in pages of its
    own asks once, where it asked twice: the list of its one run is not made. One with a head still asks three
    times, for its head's page, its runs and itself.
  - **The time** beside LMDB is owed, quiet, against "under LMDB's".
  - **Built** on `kernel/reads-by-closure`, over R8: the kernel's `Db::get_with` and `Db::scan_with`, with `get`
    and `scan` over them, and the door's `get_with` and `scan_with` on `Snap` and `Tx`. Two exemplars read by
    closure: the backup of `restore_while_open.rs`, and the document lengths of `text_index.rs`, four bytes of
    each record. 15 mutants planted by hand, 14 caught; the one left is said in plan.md's row.
- **R14.** A row of a walk in place. With R8 and R9 a scan turns no page into rows and asks the allocator once,
  and a row still costs 33 ns where LMDB's cursor steps in 10: the scan beside LMDB read 1.64 times LMDB's
  against the 1.2 predicted (The floor, the reads timed together). Sampled, a row is the walk's own loop 42%,
  the cell read 27%, and the key built again from the leaf's prefix and the cell's part 18%.
  - **Written before it was built:** of a key, a walk copies its leaf's prefix once for the leaf and what the
    key's cell has after it for the row: in the index beside LMDB, 8 bytes a row where it copied 32. A row by
    closure 17 ns at the least of rounds, from 33; the scan beside LMDB, which copies each row out on both, 7.0
    ms from 8.64 against 5.26: 1.33 times. Both times are from changes tried on a copy first, so they are
    expectations of the piece and not of a guess.
  - **What was tried, and what it said** (a row by closure, the least of rounds, loaded): the head 33.0 to 33.6
    ns; the prefix written once a leaf 28.4 to 29.2; with that, the cell read without being held to its limits
    again 13.8 to 14.1; every check kept and the reader of a cell forced inline 16.0 to 17.8; the reader marked
    inline and not forced 27.5 to 31.8, which is the head's: the compiler does not inline it for the asking. So
    what a row paid was a cell of a hundred bytes written to memory by the call and read back, not the checks,
    and no reader that checks less is needed.
  - **Built** on `kernel/a-row-of-a-walk`, over R9: `walk_on_page` writes a leaf's prefix once and cuts the key
    back to it for each row; `Leaf::cell` is inlined where it is called, its checks as they were;
    `Db::key_bytes_copied` counts what walks copy for their keys.
  - **Read, the count** (`crates/kernel/tests/in_place.rs`): 4,000 keys of 48 bytes that share 43, walked
    forward and backward, copy no more than five bytes a row and a key a page read, where they copied 192,000; a
    walk that gives one row copies its key's 48 bytes whatever its leaf's prefix is; one that gives the row
    after it too copies 49 to 53 where both lie in one leaf. Six mutants planted by hand, each caught: the
    prefix written every row, the key not cut back, cut back a byte short, not cleared at a leaf, and each half
    of the count left out.
  - **The time, against what was written** (R14 over R11, R12, R8 and R9 merged in a copy never pushed, 200
    rounds beside LMDB, load 10 to 15): a scan of 100,000 rows copied out **6.95 ms against 5.00**, 1.39 of
    LMDB's, where 7.0 ms was written and 8.64 was read before; a row by closure **16.5 ns** at the least of
    rounds, where 17 was written. The time is as written; the ratio is 1.39 and not 1.33 because LMDB read 5.00
    this time and 5.26 the last.
  - **What is left of a scan's row.** By closure, 16.5 ns against the cursor's 9.8. Copied out, 69.5 ns against
    50.0: the walk is 6.8 of that 19.5, and both make the same two copies into the same kind of list, so some 12
    ns a row is not yet accounted for. It is to be split by samples of the two side by side before anything is
    changed for it.
- **R13.** A leaf searched by parts. With R11 a get copies one page, its leaf, where the leaf is not among the
  pages kept, and that copy is what is left over LMDB's: with every leaf kept, on a copy, a get read 1.40 µs
  where the head read 1.69 and LMDB 1.35 to 1.4 (The floor, the reads timed together). The design's first answer,
  the leaf's bytes read into a page already allocated, was tried there too and bought nothing: what a get pays is
  the four thousand bytes brought through memory, not the allocation.
  - **Written before it was built:** a get of a leaf that is believed and not kept copies the leaf's first 256
    bytes, 64 bytes at each cell its search looks at and the cell it finds: under 700 bytes of a page of 4,096
    where a leaf has some thirty rows, in seven or eight copies. A get inside a snapshot **1.50 µs** at the least
    of rounds, from 1.69, against LMDB's 1.35 to 1.4: the 0.29 the whole copy costs, less what seven guarded
    copies cost over one. A leaf read by parts and read again before another is costs a whole read the second
    time, so a get of one key again and again is not slower than it was after its second.
  - **Built** on `kernel/a-leaf-searched-by-parts`, over R14. The store gives a part of a page through the
    copy's guard (`Store::part`), says whether what a page begins with is what its parent names
    (`Store::begins_as`) and counts the bytes it copies out of the file (`Store::bytes_copied`). The format says
    where a leaf's head ends, where a cell begins and how far its key and the whole of it go from its first five
    bytes (`Leaf::head`, `begins`, `extent`), and reads a cell's key alone (`Leaf::key`) by the reading
    `Leaf::cell` begins with. `Db::get_in_parts` is tried at a leaf by a tree told to (`read_leaves_in_parts`,
    which only `Hold::read`'s reader is), where the leaf is held to its structure, is not kept and was not the
    leaf last read by parts; anywhere else, and where what the page begins with is not its parent's, the get
    goes on as it did. design.md's Reads, a Decisions row and `cost.leaf-read-by-parts` say it.
  - **Read, the count** (`crates/kernel/tests/by_parts.rs`, 48,000 gets of each of two trees by a reader that
    holds its commit): a first pass in key order copies whole pages and nothing else, a leaf not yet held being
    never read by parts; a pass from leaf to leaf then copies **396 bytes a get** where a leaf has some thirty
    rows, and 1,235 where it has three hundred and its slots alone are seven hundred, of a page of 4,096, and
    under 40 pages whole where it copied one a get. The same leaf got again is read whole and kept, and a third
    get copies nothing. The hold's own tree copies whole pages. A leaf's page replaced by another leaf's is
    answered as not the child; a cell that says its key or its value goes past the page is refused, by a length
    no cell may have and by one a cell may have. In `crates/format`, at every one-byte change of the golden
    leaf, a cell read from the leaf's head and its extent alone is the cell a whole page gives, a key from its
    extent the key, and neither with the last of those bytes changed. 27 mutants planted by hand, 26 caught:
    each gate left out (told to, held to its structure, the leaf last read by parts, kept, the note of the last,
    what the page begins with), each copy left out or not held to the page's length, each count, the store's
    part read from the page's start, given by a poisoned store, past its page, or cut off and not answered as
    damage, and eight of the format's readers. The one left is the fill of the reader's bytes before a read,
    which a build with checks makes and nothing reads unless a copy is missing.
  - **The time, against what was written** (R13 over R11, R12, R8, R9 and R14 merged in a copy never pushed,
    load 9 to 12). A get inside a snapshot, R13 switched off and on in one sitting: **1.07 µs at the least of
    rounds against 1.36**, 1.22 against 1.56 at the median, 1.29 against 1.59 at the mean. Beside LMDB, 200
    rounds: **1.5 µs against 1.3**, 1.13 of LMDB's, where 1.9 against 1.3 was read before; a get with a snapshot
    of its own 1.7 against 2.3, 0.72, where 0.88 was read. 1.50 was written for the mean and 1.29 was read: the
    whole of the 0.29 the leaf's copy cost came off, where a third of it was expected to stay as the cost of
    seven copies over one. The copies of parts do not show in the time.
  - **What is left of a get.** 0.2 µs over LMDB's inside a snapshot, in a run where LMDB's median was 1.3 and
    the door's 1.5. The door's get goes through the catalog's leaf and three levels where LMDB's goes through
    three pages, and copies a leaf's parts where LMDB compares in the map. It is to be split by samples before
    anything is changed for it. A reader that holds no slot still copies a leaf whole.
- **R15.** An entry of a branch read where its search is. Sampled with R13 (12 seconds of gets, 1.22 µs at the
  median), a get by parts is: the search of its two branches a third, `Branch::entry` 19% of the whole by
  itself; the leaf by parts a third, `Leaf::open` 7% of the whole; keys compared 12%; the pages found among what
  is kept 16%. `Branch::entry` is called and not inlined, as `Leaf::cell` was before R14, and what it answers,
  an entry of a separator and a child, goes through memory at every probe of a search.
  - **Written before it was built:** no count moves: the same bytes are read and the same checks made. A get
    inside a snapshot **0.93 µs at the least of rounds, from 1.09**, and beside LMDB about 1.35 µs against 1.3,
    from 1.5. Both are from the change tried on a copy first.
  - **What was tried, and what it said** (a get by parts, the least of four rounds in turns and the least of
    their medians, load 9 to 12): the head 1.089 and 1.187 µs; `Branch::entry` forced inline 0.921 to 0.925 and
    1.025 to 1.089; the leaf opened once a get, where the search opens it some twenty times, 1.209 and 1.340
    with a helper that answers the kernel's error, and with both changes 0.948 and 1.049 against 0.921 and 1.025
    for the first alone. So opening the leaf again costs nothing, the samples in it being waits for the bytes
    just copied, and it is left as it is.
  - **Built** on `kernel/an-entry-of-a-search`, over R13: `Branch::entry` is inlined where it is called, its
    checks as they were. No test can hold it, since nothing a test reads moves; what holds a get's counts is
    R11's, R9's and R13's tests.
  - **The time, against what was written** (R15 over the six read pieces merged in a copy never pushed, 200
    rounds beside LMDB, load 7 to 10): a get inside a snapshot **1.3 µs against 1.3, 0.99 of LMDB's: it holds**,
    where about 1.35 was written and 1.5 was read before; a get with a snapshot of its own 1.5 against 2.3,
    0.63; a count 11.8 µs against 969; a scan 6.50 ms against 5.20, 1.25, which this does not change. So of
    `speed.reads-no-slower` three rows hold with the read pieces built, and the scan is what keeps its record
    from being taken.
- **R16.** A walk's leaf in the reader's bytes, and a row that lies whole given as it is. With R14 a row of a
  scan by closure is 14.2 ns at the least of rounds against the 9.8 of LMDB's cursor, and a scan copied out
  1.25 of LMDB's. Sampled and read in the machine's own instructions, a row is: the cell written whole to the
  stack every row, because the walk hands a reference to what a key has elsewhere to the reader of it, which
  almost no row has; and, a leaf, a page asked of the allocator, zeroed, copied into, put among what is kept
  and another pushed out and freed, some 2 ns a row by closure and more where the scan's own rows are being
  allocated between, the new page being memory not yet touched.
  - **Written before it was built:** a walk by a reader that holds its commit, of a leaf it has held whole and
    does not keep, reads no page to be kept and asks the allocator for none, where it read one a leaf: the
    leaf's bytes are copied once, into bytes the reader has. What the reader keeps is what it kept before the
    walk, where a walk of more leaves than are kept pushed every one out. A row by closure **10.7 ns** at the
    least of rounds, from 14.2: 12.1 with the row given as it is alone. A scan copied out, timed without its
    list dropped, 53 ns a row at the least and 56 at the median, where the copies alone are 35 and 38: beside
    LMDB about **5.7 ms against 5.2, 1.1 of LMDB's**, from 6.50. Both are from the changes tried on a copy
    first.
  - **Built** on `kernel/a-walk-s-leaf-in-the-reader-s-bytes`, over R15. `Db::walk_in_parts` is tried at a leaf
    by a tree told to read leaves in parts, where the leaf is held to its structure and is not kept: the page
    is copied whole into the bytes a get by parts uses, what it begins with is held to its parent as there, and
    the leaf is walked from them. Unlike a get's, a walk's leaf read so is read so again the next time: nothing
    is kept for a walk. `walk_leaf` gives a row that lies whole in its leaf to the closure as it is, and
    `row_elsewhere`, which is not inlined, reads a key or a value that goes on in pages of its own.
    design.md's Reads and a Decisions row say it.
  - **Read, the count.** `crates/kernel/tests/by_parts.rs`: a tree of 676 pages walked a second time by a
    reader that holds its commit reads 8 pages to be kept, then none, where it read 676, and copies each leaf it
    does not keep whole and once; a first walk reads every page whole, to be summed and held; a get's leaf kept
    before a walk of every leaf is kept after it; a walk stopped after three rows is given no fourth and copies
    one leaf or two; the hold's own tree walks as it did; a leaf's page replaced, or a cell that says it goes
    past the page, is refused to a walk as to a get. `crates/measure/tests/walks.rs`: a walk of 100,000 rows,
    some four hundred leaves where a reader keeps 256, asks the allocator once where it asked once a leaf, and
    1,000 gets from leaf to leaf of that tree ask for nothing. 14 mutants planted by hand, each caught, the
    last by a case added for it: each of the three gates left out, the header not held or the leaf passed
    over, the reader's bytes not put back or not made a page long, no leaf walked so, a walk stopped going on,
    and five of the row given as it is and of the one that goes on elsewhere.
  - **The time, against what was written** (R16 over the seven read pieces merged in a copy never pushed, load
    6 to 10). A row by closure **10.8 ns at the least of rounds**, 11.1 at the median, where 10.7 was written
    and 14.2 was read before. Beside LMDB, 200 rounds: a scan copied out **6.16 ms against 5.22, 1.18 of
    LMDB's**, where 5.7 ms was written and 6.50 was read before; a get inside a snapshot 1.4 µs against 1.4
    (0.98), with its own snapshot 1.6 against 2.4 (0.65), a count 13.2 µs against 987.
  - **Why the scan's time missed.** The row by closure is as written. The scan copied out was written from the
    door timed alone, 56 ns a row at the median, and set against LMDB's time in the measuring program, where
    the two take turns and each reads some 5 ns a row more than alone. Timed in one program in turns, the least
    of rounds and the median: the door 53.5 and 56.4 ns a row, LMDB 44.8 and 47.7. So the door is 8.7 ns a row
    over LMDB's in both places, and the error was setting a time taken alone beside one taken in turns.
  - **What is left of a scan's row**, from the two timed in one program: 8.7 ns copied out, of which the walk
    is 2.2 (10.8 against the cursor's 8.6 there). Of the other 6.5, which is the same two copies and the same
    list on both: 3.3 is read on the copies alone, where a key copied right after its last eight bytes were
    written waits for that write, and a key copied where it has lain does not; the door writes each key's end
    into the bytes the key is given from, and LMDB gives a key where it lies in the map. Some 3 ns is not
    found. **Corrected the same day, by the piece after:** that 3.3 ns is not what the scan pays over LMDB's.
    The walk that reads a cell as two parts still writes each key's end right before the key is copied, and
    its copies of a row cost the door what they cost LMDB. What the scan paid was in the walk, the cell put
    together on the stack every row and read back: R17, whose record has the readings.
- **R17.** A cell that lies whole in its leaf read as its key's part and its value. The 3.3 ns R16's record
  laid to a key copied after a write is not what the scan paid over LMDB's: with this piece the walk still
  writes each key's end right before the key is copied, and the copies of a row cost the door what they cost
  LMDB (below). The copies alone still read 2.5 ns apart with that write and without it; what that is in a
  scan is not found, and it is not a gap to LMDB. What the door's scan paid over LMDB's was found in the
  walk's own instructions, sampled while the scan copies rows out: 14 ns a row where a row by closure is 10.8
  in all, at the place where the cell `Leaf::cell` answers is put together. A cell is two parts, each with
  what it has here and where the rest lies if it goes on elsewhere, a hundred bytes, and R16's walk still
  builds it on the stack every row to hand it to the reader of a row that goes on elsewhere, reading back with
  loads wider than the writes that made it, which wait.
  - **Written before it was built:** no count moves: the same bytes of a leaf are read and the same checks
    made. A row by closure **6.7 ns at the least of rounds, from 10.8**, where LMDB's cursor steps in 8.6 in
    the same program; a scan copied out 43.4 ns a row at the least and 48.2 at the median, where LMDB's reads
    45.8 and 50.7 in turns with it: beside LMDB in the measuring program **about 5.2 ms against 5.2**, from
    6.16. All from the change tried on a copy first, both timed in one program in turns this time.
  - **Built** on `kernel/a-cell-that-lies-whole`, over R16. `Leaf::cell_here` answers, for a cell neither of
    whose parts goes on elsewhere, the key's part and the value as `Leaf::cell` gives them, holding the cell to
    what `Leaf::cell` holds it to: its place, the five bytes it begins with, the flags, the most a key and a
    value may have here, and the page's end. For a cell that says it goes on it answers none, having held the
    five bytes, and the cell is then read whole. `walk_leaf` reads each row so and gives it; `row_elsewhere`,
    not inlined, reads the rare other with `Leaf::cell` as before. No design changes: the same bytes are read
    and the same things refused.
  - **Read, the count.** No count moves, so what holds the piece is that the new reader answers as the old.
    `crates/format/src/leaf.rs`, `a_cell_that_lies_whole_is_read_as_its_cell_is`: every byte of the golden leaf
    made every value it can be, and each cell read both ways: 24,634 times a cell that lies whole is the same
    two slices where they lie, 24,594 times one that goes on elsewhere is none, 4,489 times a cell is refused
    for the same reason by both, and 45 times one that says it goes on is none here and refused whole, never
    for its lengths. `crates/kernel/tests/in_place.rs`: a row whose value lies in pages of its own, walked
    alone, is given whole and its key's 48 bytes counted. 19 mutants planted by hand, each caught, two by
    cases added for them: eleven of the reader (a cell past the last, a place among the slots, each flag
    check, each length, each of the two that say a part goes on, the key or the value read a byte on, the
    lengths held after the cell is called one that goes on) and eight of the walk (a key or a value elsewhere
    not read, either row's key not cut back to the prefix or not counted, a row that goes on passed over, a
    walk stopped at one going on).
  - **The time, against what was written** (R17 over the seven read pieces merged in a copy never pushed, load
    10 to 12, another session's build running beside it). A row by closure **6.7 ns at the least of rounds**
    as written, 6.8 in a second sitting, where LMDB's cursor steps in 8.8 in the same program. A scan copied
    out in that program 44.8 ns a row at the least against LMDB's 47.4, and 54.2 against 54.7 in the louder
    sitting: the copies of a row cost the door 38.1 and LMDB 38.6. Beside LMDB in the measuring program, 200
    rounds, twice: a scan **5.07 ms against 5.31, 0.95 of LMDB's**, and 6.90 against 7.03 (0.98) in the louder
    run, where 5.2 against 5.2 was written and 6.16 against 5.22 was read before. A get inside a snapshot 1.4 µs
    against 1.4 (1.00) and 2.0 against 1.9 (1.06); with its own snapshot 1.5 against 2.4 (0.64) and 2.2
    against 3.3 (0.67); a count 13.0 µs against 1.01 ms and 14.2 against 1.30 ms (0.01).
  - **What is left.** A scan is under LMDB's. A get inside a snapshot has read 0.99, 0.98, 1.00 and 1.06 of
    LMDB's in four runs: it is at LMDB's and has no margin, so `speed.reads-no-slower` holds or does not by
    the run. What a get still pays that LMDB does not, from R15's sample: finding its three kept pages, a
    sixth of it, and the leaf's parts copied where LMDB compares in the map.
- **R18.** A reader's kept pages are found in a table, not an ordered map. A get looks for three or four kept
  pages, and `Kept` found each by going down a `BTreeMap` of 256 to 1,280 numbers: by R15's sample 16% of a get
  inside a snapshot, which is at LMDB's with no margin (0.98 to 1.06 by the run), the one read row that holds or
  fails `speed.reads-no-slower` by the run.
  - **No count moves**, as with R15: the same pages are kept, copied and let go. What holds it is the table held
    to an ordered map over 80,000 puts, gets and takings-out drawn at random, among them numbers put again, and
    numbers whose slots crowd (`store.rs`, `a_table_of_pages_answers_what_an_ordered_map_answers`): after each,
    the answer is the map's, the count is the map's and half the slots are free.
  - **The time was read before the piece was written, not written before it**: a first cut of the table in a
    copy never pushed, beside the map in turns, four rounds under load 37 (2026-12-11). A get inside a snapshot
    976 ns against 1,015 at the least of rounds, 1,098 against 1,188 at the median: 4% to 8%, where a look that
    cost nothing would give 16%. Read again quieter (load 5 to 7, six rounds in turns, the same two programs):
    866 to 880 ns against 909 to 924 at the least of rounds, every round under; 975 to 1,036 against 1,044 to
    1,094 at the median, but for one round of the table's at 1,177. **5% at the least and 6% at the median.** It
    is owed beside LMDB in the measuring program, over the read pieces merged.
  - **Built** on `kernel/kept-pages-by-table`, over E4: open addressing, a number's slot its bits mixed, half the
    slots free, and what follows a number taken out moved back into its place. 11 mutants planted by hand, each
    caught; one of them, a table that grows only when full, did not end until the half-free rule was held at
    every step and not every 257th.

## The checkpoint

A checkpoint is taken about every 370 steps, as design.md's backpressure says, and is three syncs: the data file
(41 ms), the journal (5 ms), and the journal again after the checkpoint's record (7 ms). The write that passes the
bound waits for all of it.

- **C1. In the background.** design.md has a checkpointer in the background and plan.md owes it ("Checkpoints are
  not taken in the background"). A door's database is one thread's, so this is a decision about whose thread
  takes it before it is code. *Protocol*: the journal model's checkpointer already runs beside a writer.
- **C2. Two syncs or three.** design.md appends a checkpoint's record only once its commit is published durable,
  and says why ("A checkpoint record is of a durable commit"). One sync of the journal after the record would
  cover both. Read that paragraph and the model's rule for it before proposing it: if the rule can be turned off
  with nothing broken, it is a saving; if not, it stays three.

- **C3. The chain begun again by the checkpoint.** *Protocol.* A commit begins the chain of space pages again,
  saying the whole space from nothing, once the pages written since its last whole are as many as that whole was
  (`write_space_after`): so a follower reads at most twice the whole. The whole is every free extent, every waiting
  one and every dropped subtree, about 16 bytes each, and the file's end, and whichever write trips the ratio writes
  all of it: 51 pages by a commit of one key in a tree of 2 million rows, which every other such commit says in one
  (E2's table, 2026-12-09). Over a thousand settled commits of one key there, the whole was written 14 to 31 times,
  45 to 72 pages each, and the chain came to a mean of 2 pages a commit; at the
  worst nothing bounds it but how broken up the space is, and it is a step that takes several times as long as the
  ones beside it. Change: the checkpoint writes the whole, which already syncs the data file and is off a step's
  path, and a commit writes only its change; the bound on what a follower reads is kept, by the checkpoint taking a
  whole where the chain has passed the ratio, and by a commit doing so still where no checkpoint has come in time,
  with that said as a count. Its model first: which chain a follower, a recovery and a second writer read while the
  checkpoint's whole is written and not yet named. What closes it: over a thousand settled one-key commits a
  commit's chain pages are one at the most, counted, checkpoints among them; and the follower's bound, asserted as
  it is now. After C1, since whose thread takes a checkpoint decides who writes the whole.
- **C4. Every commit held until the second checkpoint** (a defect, fixed 2026-12-12, #428). With no checkpoint nothing
  was held, so the commit after one that stopped using a linked value was given its extent; a crash that lost the
  commit stopping using it left the link replayed from the empty database naming the other commit's pages
  (`staged.rs`). With one, the newest was held, but the first trims nothing, and a recovery whose one checkpoint did
  not verify replayed a plant onto pages the commits after it were given (`plants.rs`, found in review). A fall back
  is said as held before itself, since none before it now means the empty database, which the recovery after it would
  hold back to past what the session gave out (`staged.rs`). And a recovery starts nowhere older than what is held
  before the newest, nor from the empty database once anything is, which a journal whole in its first segment let
  it (`plants.rs`, found in review). What it
  costs: a database grows until its second checkpoint, two windows of the pages waiting at `BACKPRESSURE`, 16 MiB
  each, in a new file. The measure's load takes its first checkpoints early, a load commit writing more than 16 MiB,
  and 52 in all, so the rows, which come after it, do not move by it: predicted, the file after the load within a
  hundredth of what master leaves and every row within its turns' spread.
- **C5. Young pages** (design.md, Reclamation; `models/young.rs`, #429; the code, the kernel's writer's). A page born
  after the newest checkpoint, the commit a checkpoint is being taken of and every plant no checkpoint at or past it
  is published since, is in no checkpoint's tree: it is given out again once no reader, root kept or newest commit
  holds it, and is not counted among the pages that force a checkpoint. Every page written between two checkpoints
  waited for the second: in the reply appended to about 41,500 a checkpoint, each written back by its sync and each
  among the pages that forced the next. Read on the trial (#427, with known holes, run 49003964676, by turns): the
  data file's checkpoints in the reply appended to with nothing synced 82, 2 and 82; the row 24.99 s, 10.12 s and
  37.13 s, 6.17, 3.66 and 6.77 of LMDB's. What the code has that the trial did not: youngness said in the space's
  chain by the top bit of the number a page waits under, so a recovery and a follower have it; a noted word that
  holds a checkpoint being taken in another process and a plant; and a recovery that decides youngness commit by
  commit as the session did. **Written before the run**, against master's turns on one runner: the reply appended to
  with nothing synced under 3 checkpoints of the data file and within the trial's 8 to 12 s; the app's reply with
  nothing synced under a second, about a third of master's; the step with nothing synced at LMDB's or under,
  1.7 to 2.2 ms; the rows made durable a quarter to a fifth of master's time, having paid the same checkpoints; the
  file within a tenth of master's after the replies. A miss on the reply appended to would be the noted word or a
  plant holding what the trial gave out: the measure's load plants nothing, so it is the word, a checkpointer that
  died, which the measure has none of.
  **Read** (#433 merged at 8da6eb5; run 49044518189, its crates at 271bd80 over master `c5be0bf`, four turns,
  master, young, master, young, page writes counted between checkpoints). Each row at the median, master's two turns
  against young's two:

  | Row | Master | Young | Written before | |
  | --- | --- | --- | --- | --- |
  | The reply appended to, nothing synced | 35.68 and 36.44 s, 83 checkpoints each | 11.17 and 9.65 s, none | under 3 checkpoints, 8 to 12 s | held |
  | The app's reply, nothing synced | 2.58 and 3.18 s, 4 checkpoints | 571 and 474 ms, none | under a second, a third of master's | held, a fifth to a seventh |
  | The step, nothing synced | 4.50 and 5.40 ms | 1.86 and 1.84 ms | 1.7 to 2.2 ms, at LMDB's or under | held, at it and not under |
  | The reply appended to, made durable | 58.13 and 47.03 s, 82 checkpoints | 11.94 and 9.63 s, 2 | a quarter to a fifth | held, 0.21 |
  | The app's reply, made durable | 4.54 and 4.44 s, 5 checkpoints | 916 and 865 ms, none | a quarter to a fifth | held, 0.20 |
  | The step, made durable | 3.94 and 4.95 ms (0.51 and 0.44 of LMDB's), 1 checkpoint | 2.73 and 1.84 ms (0.46 and 0.38), none | a quarter to a fifth | **missed** |
  | The file after the load | 1,336,672,256 bytes (LMDB's 1,387,528,192) | 1,417,674,752 bytes | | 6.1% over |
  | The file after the rows, at the last checkpoint | 1,344,536,576 bytes | 1,417,936,896 bytes | within a tenth | held, 5.5% over |

  **The step made durable missed:** it took one checkpoint on master's turn, so its time is its own sync, which young
  pages do not touch; the quarter to a fifth was the replies', whose time was the checkpoints'. What it gained of
  master's is the turn's: LMDB's own step made durable fell as much on the same turns (7.68 to 5.88 ms, 11.13 to 4.81),
  and of LMDB's the row is all but unmoved. **Not predicted: the file is larger, not smaller,** by 6.1% after the load
  by the measure's own lines, and 2.2% over LMDB's where master's is 3.7% under it. The growth is the load's, not the
  rows': 42.7 MB between the load's last checkpoint (1,374,945,280 bytes) and its end, where master's load grows nothing
  after its last; the rows then add 262,144 bytes where master's add 7,864,320, a thirtieth (read first off the
  checkpoint lines as the rows' growth, by me and by hardwood-performance, and corrected in review). What the counts
  point to, not read apart: the load took 49 checkpoints where master's took 52, pages waiting young forcing none, so
  more of its last commits fall after its last checkpoint, and what they let go that is not young waits for two
  checkpoints as it did, where master's checkpoints had given it out. Two kinds are not young: a tree page born before
  the newest checkpoint, and every extent of a value, whatever its stamp, since only a tree page a commit stops using is
  asked its stamp (`tree/build.rs`, and the chain before in `tree/chain.rs`); the load writes a value every hundredth
  row. Which of the two is the 42.7 MB is not measured: a count of what waits at the end, by kind, would say
  (hardwood-performance's probe, at the next reading). Either waits no further than the bound, a quarter of the file,
  past which the pages waiting force a checkpoint as before (hardwood-performance, in review).

  **Against LMDB on the same turns**, by the measure's lines, the unsynced rows are still over it: the step 1.06 and
  1.12 of LMDB's (1.86 against 1.76 ms, 1.84 against 1.65), from 2.43 and 1.85 on master's; the app's reply 2.81 and
  3.04 (571 against 203 ms, 474 against 156), from 8.87 and 7.15; the reply appended to 3.02 and 3.08 (11.17 against
  3.70 s, 9.65 against 3.14), from 7.52 and 6.43. Every row made durable is under LMDB's. What is left of the three is
  W13 and W14, and what the commit split names.

## Beside the speed work

### D1. A wait for a commit that gives up

Writer: the kernel's. Written on `door-wait-deadline` and never built or tested.

**What is wrong.** `Db::wait_for_commit(after)` sleeps on the wake word until a commit is published, with no end.
A thread blocked there cannot be stopped when its database closes. plan.md owes it under "Threads, and a wait
that ends".

**What to do.** `Db::wait_for_commit(after, within)` waits no longer than `within` and answers none at it, so a
blocked thread looks up at least that often and stops once its database is closed: the door's call, the kernel's
`Hold::wait_for`, the wait of each system given a time, and the simulated system's. A wait that a close
interrupts at once is not built, as plan.md says.

**Before code.** The wake word and who writes it do not change, so nothing is modelled. If building it shows
that a word two processes see is added or read differently, it is a protocol and its model comes first.

**What closes it.** It builds on the three systems and its tests run. A check on the simulated system that a
wait answers none at its time with no commit, answers the commit when one is published first, and that a wake
lost to the time running out is not a commit lost: the next wait for the same `after` answers at once. A test
on a real system that a thread blocked in a wait ends within its time of the database's close. Hand plants on
each comparison of a time. design.md's line for `db.wait_for_commit` and plan.md's entry change with it.

**Traps.** A time on a real system is a clock's: which clock, and what a suspended machine does to it, is said
in the system's code. A wait given a time that has passed answers none and does not sleep. Windows' wait takes
its time in milliseconds and the others in finer steps: round up, never down to a wait of none that spins.

### D2. An open that writes nothing

Writer: the kernel's and the door's. Asked for by elmdb in #263; it blocks elmdb's move onto the kernel from merging, and no speed
piece waits on it.

**What is wrong.** design.md (Platform, "Read-only media") says a database opened without its lock file reads
the newest checkpoint its journal records and nothing newer. Nothing does that. `Db::open_with` goes through
`hardwood_sys::Directory::open`, which makes the directory, makes and locks a session file in it and opens the
data file to write, and each of those is refused on a file system mounted read-only.

**Decided: the second way below** (2026-12-09). elmdb said on #263 what it needs: commits already answered
durable are seen by a read-only open after the writer was killed before its close. A close's checkpoint cannot
give that, so the open replays the journal in memory. It is a protocol piece: its model comes first, and
design.md's "Read-only media" is rewritten in the model's pull request.

**What was to be decided.** What such an open sees. elmdb's contract is that a
database written, made durable and closed, then mounted read-only, answers with everything committed before the
close, and a small database may never have taken a checkpoint. Two ways, and the first is the smaller:

1. **A close leaves a checkpoint at the newest commit**, where it is the last process out, and a read-only open
   reads the newest checkpoint, as the design says. Then what is missing is the close's checkpoint and the
   open. A database not closed (a process killed, power lost) is read at its last checkpoint, which is older
   than what was acknowledged durable. Through what the caller is told so (what the open answers, or a word
   it can ask of the open) is one of the things design.md decides here.
2. **A read-only open replays the journal past the checkpoint in memory**, writing nothing. It sees everything
   durable whatever happened, and it is a second recovery that writes to memory where the first writes to the
   file: new protocol, a model first.

**A read with no lease.** Nothing stops two checkpoints passing in the middle of a read. A page the read
reaches is then given out again, and the read meets one that fails its sum or is not the child. What it is
answered is decided as R1's reader's is, by a check after the read: it reads the journal's checkpoints again,
and if its own is no longer the newest or the one before, it expired; if it still is one of those two, the
page is damaged. A reader that answers damage for both would refuse a sound database for a writer's progress.

**What closes it.** A claim, written before the code: `open.writes-nothing`, due at stage 5, by `Sim`. An
open of a directory whose system refuses every write, growth, lock file and sync answers reads of the newest
durable commit, a writer killed before its close among the cases, and asks the system for none of them (a count
of calls, all zero); every write through it is refused; a read during which a writer through another mount
moved two checkpoints on is answered that it
expired, and a read that meets a page written wrong under a checkpoint still the newest or the one before is
answered damage: the case asserts each answer. Outside the ledger, elmdb's own check, on a mount that is
read-only in fact, in its repository.

**Traps.** No lock file means no slot and no lease: nothing tells a writer on another mount that the reader is
there, which is why the reader is safe only on the newest checkpoint or the one before. The open checks (device,
inode, size) still hold. A reading store (R1) is already never written; the directory and the lock file are what
is left.

### D2c. A writer that goes idle vouches for what it synced

**Whose:** the kernel's writer (its model before its code: a record is appended under the writer lock by a
sync). The measurer takes the reading again.

**What is wrong.** D2b made a read-only read's check read only what is new, and what no record yet vouches was
synced. A writer that has synced and has nothing more to write leaves its durable number in the lock file, which
a read-only open cannot see, and appends no record that carries it: so every read through `ReadOnly` reads again
the whole tail since the last record that vouched, for as long as that writer lives.

**The reading** (the measurer, 2026-12-10, on master at eb8bb89; `read_only_get`, an example of
`hardwood-measure`; a real machine, load 9 on 10 cores, unrecorded). A get, one `read` a get, 2,000 of them,
after commits of one 500-byte put, the last waited durable. The journal keeps 1 to 2 MiB whatever was written.

| Commits | Through `Db` | `ReadOnly`, writer closed | `ReadOnly`, writer open and idle | `ReadOnly`, the gets in one read |
|---|---|---|---|---|
| 100 | 2.4 to 4.0 µs | 3.8 µs | 393 µs | 0.3 µs |
| 2,000 | 2.9 µs | 3.9 µs | 7,342 µs | 0.6 to 3.6 µs |
| 30,000 | 3.0 µs | 4.1 µs | 2,685 µs | 0.5 to 1.7 µs |
| 120,000 | 3.2 µs | 4.3 µs | 264 µs | 0.5 µs |

With the writer closed D2b holds: a microsecond over `Db`, flat in the journal. With it open and idle a get is
0.26 to 7.3 ms, by where the last vouching record happened to lie.

**What is done.** The writer vouches when it goes idle: a sync that finds nothing committed after what it made
durable appends a record that carries the durable number.

**What closes it.** The model, then the count D2b asserts on `Sim`, with a writer open and idle: from the first
read after the vouching record, a read asks for one record and eight bytes. Written before it is read, by the
kernel's writer: a get with a writer open and idle costs what a closed writer's does. The measurer reads the
table again and the third column comes to the second.

**Traps.** The record is an append, and so wants a sync of its own before it vouches for itself: what it says is
of the commits before it, which are synced, and a reader must not take it for more. A writer that commits
steadily never goes idle and already vouches by its next record. Many processes each going idle must not each
append one.

### D3. The durable path, counted and timed

Writer: the kernel's for the count, the measurer for the reading. From apack-state's gate (2026-12-10): apack
lets a step's answers out only once its commit is durable, and elmdb on the kernel makes it so by `Db::wait_durable` when
an answer is held. So after a write on an idle system every answer waits one sync, and what a user feels of
hardwood is this path and not the step's 0.3 ms.

Nothing holds how many syncs that is. The kernel's tests count a sync in one place, a lent file's
(`store.rs`), and no claim says what a round of `wait_durable` asks of the system.

1. **The count, a claim first.** `cost.one-sync-a-round`: `wait_durable(seq)` on a session where commits up to
   `seq` and past it are not yet durable asks the system for one sync of the journal and none of the data file,
   and answers every commit made before the sync began durable; a commit asks for none. Asserted on the
   simulated system at 1, 10 and 100 commits waiting, with the calls of every kind listed, and the plant that
   syncs a commit at a time killed by it. A checkpoint's syncs are its own and are counted apart: a write that
   passes the journal's bound runs one, and what it syncs is said in the same test.
2. **The reading, on a real machine.** `speed.durable-commit-faster` is held by a record taken on a runner
   (1.18 ms alone against LMDB's 2.60, 2.88 ms from 4 processes against 7.50), and a runner is a virtual
   machine whose disk is its host's to flush: the ratio stands, and the time a user waits is not known from
   it. The same reading is taken on a real machine, alone and from 4 at once, and recorded beside the runner's.
   Written before it is read: alone, one `F_FULLFSYNC` and the commit's write, 3 to 4 ms, by
   `os.barrier-fsync-cost.macos`; from 4, the same a round, since one sync answers all that waited. The run is
   short, bounded, and the others are told before it starts. It is read again after W5 and W6.

   **Read, 2026-12-10, at f7a3670** (an M1 Pro, loaded: 10.7 on 10 cores, so the times are indicative and the
   ratios are what stand). Alone: 4.07 ms on the door against LMDB's 8.97, 0.45 of it, as written. From 4 at
   once: 16.03 ms against 30.96, and 236 commits a second between the four against 124. **What was written
   for 4 is wrong, and it is a finding.** 236 a second is one commit every 4.2 ms: a sync a commit, one after
   another, and each of the four waits for the other three. `Hold::sync` syncs outside the writer lock, so
   commits are made while a sync runs, but a process whose commit a sync in flight does not cover starts a
   sync of its own, and the drive takes them in turn. One sync at a time, and the next for everything
   committed since, would answer each commit in under two syncs and the four at about four times the rate.
   That is across processes, which (1)'s counts in one process do not show. It is put to (1) as a count of its
   own: 4 processes each committing and waiting, syncs made against commits answered.

   **Read four times that day, and the record is the last.** The machine was never quiet (the system's storage
   scan and index, then the others' checks), and the reading did not move with it: alone 4.07, 3.97, 3.97 and
   3.96 ms at loads of 10.7, 19.8, 11.8 and 5.2 against LMDB's 8.97, 8.04, 7.99 and 7.99; from 4 at once
   16.03, 15.99, 12.97 and 14.01 ms against 30.96, 33.09, 31.99 and 31.99, and 236, 228, 293 and 277 commits a
   second against 124, 116, 123 and 124. So it is the disk's reading: alone it is settled at 4 ms, half of
   LMDB's, and from 4 it is 13 to 16 ms and a sync a commit each time. The code read is f7a3670's; the
   record's commit is this branch's, which changes no code.
3. **The durable number, read.** The lock file keeps it in one word, and the door answers only whether one
   commit is durable (`Db::durable(seq)`). elmdb's worker gets the number today by asking of the newest commit
   after its round, which is enough. A read of the word itself is built when elmdb files it, and is then a row
   of [What elmdb asks](#what-elmdb-asks).

   **Either way it is a number of one epoch.** A commit at or before it is durable only if it is of the same
   epoch: one of an earlier epoch is answered by where its epoch ended (`durable.answered-by-its-epoch`), and
   the recovery that began the later epoch may have lost it. A consumer that keeps one number and lets out
   every step at or before it lets out a lost step when the number crosses a recovery in a process that
   lived through it (a sync that failed, then `Db::write` recovering, which its doc says may lose commits).
   So the worker answers a number of the asked commit's own epoch and never the newest commit's, and a
   consumer asks of its last commit of an epoch before it lets anything of a later one out. Sent to elmdb
   and to apack-state on 2026-12-10; a read built here returns the epoch with the number and says this.

**Decided with it (2026-12-10): no weaker sync level.** The owner gave the decision to the measurer that
day, who made it. design.md had `F_BARRIERFSYNC` as one that could be
offered once measured. It is measured, 0.45 ms against 3.03, and it is not offered: durable has one meaning, a
power loss survived, and what apack lets out is promised on it. The 2.6 ms it would save is under a frame and
only on an idle system; under load one sync answers all that waited. What this piece does for the wait is make
the full sync as few and as small as it can be: one a round (1), inside space already there, and asked for only
when an answer is held. [not-building.md](not-building.md) has what would bring a weaker level back. A reading
to go with (2): how many syncs a second a real consumer asks for, since a drive flushed hundreds of times a
second is the cost a wait of 3 ms does not show.

### D3b. One sync at a time across processes

*Protocol.* Writer: the kernel's, the model first. After D1 and the model are on master; its code is on
`kernel/group-sync`.

**What is wrong.** design.md said a sync lock guards group sync, and none was built. A process that waits for
its commit to be durable syncs for itself, and one a sync in flight does not cover starts its own: from four
processes that is a sync a commit, each waiting for the other three (D3 (2): 13 to 16 ms a commit and 228 to
293 commits a second between the four, where one alone is 4 ms).

**What to do.** The rules of `crates/models/src/group_sync.rs` (`durable.one-sync-at-a-time`), each a plant
that breaks the model when it is taken out:

1. A sync is begun only under a sync lock, the system's and the open's, let go as its holder dies.
2. The lock is tried and never waited for in a call, with a look at the durable number between tries.
3. Under the lock the durable number is looked at again, and nothing is synced if it has come to the commit.
4. A sync notes every commit made as it begins, whoever made it.
5. The durable number is raised once the sync has returned.
6. The writer lock comes before the sync lock and never after.
7. A checkpoint's syncs are under the sync lock, and its sync of the data file is nobody's waiter.

**Read by the measurer, and what is still asked** (#332, on the model at debc023):

- A. The process that lets the sync lock go to append again takes the writer lock: tried, as the model has it,
  and not waited for in a call, or a waiter whose commit another's sync made durable sits behind every writer.
- B. What a waiter does between tries is the wake word, bumped after the lock is let go, and a waiter woken
  looks before it tries. A sleep between tries is lost at every handoff.
- The checkpoint as the kernel has it, the data file synced with the writer lock let go, is read when the
  model that has it is pushed.

**What closes it.** The model on master with A in it. A count on the simulated system: four opens each
committing and waiting, syncs made against commits answered, with two opens in one process among them and a
checkpoint in the run. And the reading of D3 (2) again, with the time a commit waits and the longest wait
beside the rate. Written before it is read: under two syncs a commit, 8 ms, and about four times the rate
from four, 1,000 commits a second.

## What elmdb asks

elmdb is what hardwood is for, and what it asks is an issue here. Each is closed one of two ways: landed, by the
piece named, or refused, with why written on the issue. One that is neither when the rest is done holds the
landing. A new request gets a row here in the pull request that answers it.

| Issue | What is asked | Where it is | Whose |
| --- | --- | --- | --- |
| #263 | An open of a directory mounted read-only | [D2](#d2-an-open-that-writes-nothing), the second way | The kernel's writer |
| elmdb#382 | Decide whether a database without application metadata has any other trees | `use.initialize`, snapshot and writer checks in `crates/exemplars/tests/initialize.rs` | The kernel's writer |
| #204 | What an open restored; a restore of many trees | [E1](#e1-what-is-left-of-204): closed, by the tests named on the issue and the reading of #319 | The kernel's writer |
| #275 | Larger branch pages, before the format is fixed | [E2](#e2-what-a-larger-page-buys): decided by the owner, 2026-12-17: the page stays 4 KiB and the format as it is. Closed | The measurer read; the owner decided |
| #274 | Reads that hand a closure the bytes | [E3](#e3-reads-by-closure), with R7 to R9: built | The read path's writer |
| #273 | Many sorted keys in one descent | [E4](#e4-many-sorted-keys-in-one-descent), after R8: built | The read path's writer |
| #318 | A live process found gone on a filesystem where a link is a node of its own | #323: the own file named by a rename that never replaces. Shown by `.github/workflows/fuse.yml`, two openers over LazyFS each night: red with the link (#325), green with the rename. Closed by it | The kernel's writer |

### E1. What is left of #204

Writer: the kernel's and the door's. The issue's last comment asks two things, and plan.md ("What elmdb's write
path asks besides") says both are built. Neither is closed until what elmdb said is held by name.

1. **What an open restored.** `Db::restored` and `Hold::restored`, with `crates/kernel/tests/restored.rs`. Each
   of elmdb's four sentences is held to a test by name: a clean close and reopen says nothing; a recovery, then
   a write shorter than the one cut, a clean close and reopen says nothing; a recovery says the commit it came
   back to; an open syncs nothing. A sentence no test holds is a tests-only pull request.
2. **A restore of many trees against `LEASES = 64`.** A restore's loads run inside the write that plants them
   and lease nothing, so the bound does not rise. `crates/hardwood/tests/loads.rs` restores 70 trees
   (`LEASES + 6`) of a few rows each. elmdb's figures are 100 trees, the largest 300 MB, and the check is made
   at them: 100 trees in one write, one of them many extents long, with a count that no lease was taken, and
   what the write holds in memory while it loads said as a figure. The largest tree at its real size is a
   reading on the runner and not a test.

The issue is then answered with which test holds which, and closed. The simulation `Db::restored` does not
have is [After the speed work](#after-the-speed-work)'s third item and stays there.

**Read, #319.** On Linux and on macOS, to the byte the same: 100 trees in one write, the largest of 2.3 million
rows, a data file of 388 MB. The heap held 18.85 MB at the most past what it held before the write, at the
largest tree's last rows, 4.9% of the file, and all of it is let go when the load is sealed. It rises by
doublings of the list of leaves (2.2, 5.6, 10.0, 18.9 MB), so a tree of this size reads at 10 or at 19 by where
the doubling falls. 1.1 MB stays through the write, the pages it keeps, the same after fifty trees as after a
hundred.

### E2. What a larger page buys

Nothing is to be built to answer this: `file::Header::new` takes a page of any power of two from 4 to 64 KiB
already. It is a reading, and then a decision, and the decision is due before the format's golden files are
called fixed.

**The reading.** On the runner, for trees of 100 thousand, 500 thousand and 2 million keys, of keys of 8, 16
and 64 bytes, at pages of 4, 8 and 16 KiB: the tree's height; pages and bytes read by a point read, cold and
kept; what a commit of one key writes in pages and bytes, and of a hundred keys spread; a scan of a thousand
rows; the file's size. Counts first, from the simulated system, and times beside them. The figure expected
before it is read: at 4 KiB a branch holds a child in 50 bytes and its key, so about 60 of 16-byte keys and 35
of 64; at 16 KiB four times that, which takes a level off between about 200 thousand and 13 million keys of 16
bytes, and every page a commit writes is four times the bytes to sum, hash and write.

**What limits a branch** (counted 2026-12-09, the reading's first tables). About 48 entries at 4 KiB whatever
the key's length, since separators are shortened: what is left of an entry is the child, 50 bytes (the page 6,
its sum 4, its stamp 8, the interval's stamp 8, the count 8, the hash 16), with 5 of slot and separator
header. So a larger page is one way to more children a branch, and a thinner child is another, which writes no
more bytes where a page of four times the size writes four times. Nothing the child says is dropped. The hash
and the sum have a reason to be as wide as they are. The rest have none that the kernel's writer finds: no
field is aligned now, a search compares separators and decodes only the child it takes, pages are written whole
and never in place, and the golden bytes are not yet fixed. The stamp and the interval's as differences from
the branch's own stamp, never negative and 1 to 4 bytes within an epoch, and the count in the bytes it needs,
take 15 to 18 bytes off: about a third more children a branch. The reading says, by arithmetic from the
counted entries and marked as arithmetic, the height each tree would have at 4 KiB with a child of 34 bytes,
which is those differences and that count, and of 30, the least a thinned child can be; 26 would be the page,
its sum and the hash alone, and is not a way. A 34-byte child takes no level off at 4 KiB and 2 million rows
(E2's extended reading), the tree the step is measured on. The same tables are of trees grown by puts at
random, whose pages settle near two thirds full as any tree cut into even halves does; a load, and puts in
order, fill a page to its end, so the reading also says, for each way of building, the bytes used of a leaf
and of a branch, the height, and the height at a branch filled to its end (71 entries at 4 KiB).

**What it decides.** Written in design.md with the reading, one of these or two together: pages stay 4 KiB; the door
makes databases at another size by default; a branch page of its own size; a thinner child. The last two are changes
to the format, each a piece of its own with golden pages, the kernel's writer's. A value lies in its leaf up to a
quarter of a page, so the size also moves where elmdb's rows spill: that is read too, on rows of 400 bytes, 2 KiB
and 6 KiB.

**Read** (2026-12-09, run 48380488055; #285 has every row, with keys of 8, 16 and 64 bytes at 100 thousand, 500
thousand and 2 million). Counted on the simulated file, rows put in no order, keys of 8 bytes; the cold read's
pages include the catalog's one:

| Rows | Page | Height | A cold point read | A scan of 1,000 rows, cold | A settled commit of one key | Of a hundred spread | The file |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 500 thousand | 4 KiB | 4 | 5 pages, 20 KiB | 19 pages | 6 pages, 24 KiB | 170 pages, 0.7 MB | 87 MB |
| 500 thousand | 8 KiB | 3 | 4 pages, 32 KiB | 10 pages | 5 pages, 40 KiB | 136 pages, 1.1 MB | 62 MB |
| 500 thousand | 16 KiB | 3 | 4 pages, 64 KiB | 7 pages | 5 pages, 80 KiB | 112 pages, 1.8 MB | 62 MB |
| 2 million | 4 KiB | 4 | 5 pages, 20 KiB | 18 pages | 6 pages, 24 KiB | 217 pages, 0.9 MB | 197 MB |
| 2 million | 8 KiB | 4 | 5 pages, 40 KiB | 11 pages | 6 pages, 48 KiB | 184 pages, 1.5 MB | 262 MB |
| 2 million | 16 KiB | 3 | 4 pages, 64 KiB | 7 pages | 5 pages, 80 KiB | 139 pages, 2.3 MB | 343 MB |

**What argues for a larger page is at 500 thousand rows**, the top of what #275 gives for elmdb's main tree: 8 KiB takes
the level off there as 16 does, writes 1.6 times the bytes a commit where 16 writes 2.6 to 3.3 times, and the file is
shorter. Pages of 8 KiB were never timed. Which size gives the shorter file turns on the rows: at 500 thousand of
64-byte keys it is 132, 181 and 134 MB. A 4 KiB page writes the fewest bytes a commit at every size read.

At 100 thousand rows the three sizes give one height, but for keys of 64 bytes, which are a level higher at 4 KiB,
and files within 3 in 100 of one another. A commit of one row of 400 bytes, 2 KiB and 6 KiB writes 3, 4 and 5 pages
at 4 KiB, and 3, 3 and 4 at 8 and at 16. Timed, the door with every page at 16 KiB against the door at 4: a step 28
in 100 slower by whole blocks, a reply as the app writes one 10 (49 pair by pair) and a reply appended to 16
(2026-12-14, above, "The door made with pages of 16 KiB").

**Decided** (2026-12-17, by the owner, on #275): the first of the four. Pages stay 4 KiB by default and the format
stays as it is. The level a larger page takes off is had by whoever asks for it, with `Options::page_size`. A branch
page of its own size was never built, so what it costs to write is not known; it and the thinner child are in
[not-building.md](not-building.md) with what would bring each back. Nothing is owed here before the golden files are
called fixed.

### E3. Reads by closure

R9 gives a scan's rows to a closure, and plan.md owes it. #274 asks the same of a point read. It is closed by
R7 to R9 where they come to this, and by a piece after R9 for what they leave: a get and a scan on `Snap` and
`Tx` that hand a closure the key and value as they lie in the page, or in the value's own pages put together
once, with a scan stopped by what the closure answers. Its count, asserted on the simulated system and in the
door's exemplars: no allocation for a row that lies in its leaf, and one for a value in pages of its own. The
copying `get` and `scan` stay, written over these.

Built with R9 (2026-12-11), and its count read as written: none for a row in its leaf, one for a value in pages
of its own that lies in one run. What it leaves: a value with a head asks three times, and a scan's key is
put together in a buffer where a leaf with no prefix could lend it as it lies.

### E4. Many sorted keys in one descent

After R8, since it walks a page's bytes as R8 leaves them. `Snap` and `Tx` take keys in ascending order and
answer each, going down from the root once and from then only as far up as the next key needs: the next key
is looked for in the leaf held, then under the branch held, and so on up. It gives values as E3 does. Keys
out of order are refused, not sorted.

**Its count.** The pages read are the distinct pages on the keys' paths, no more: k keys in one leaf read a
path once, not k times, and k keys in k leaves under one branch read the branch once. The check counts page
reads on the simulated system for both, and for keys spread over the whole tree, where it must cost no more
than k gets. The reading: 150 and 450 keys of a tree of 500 thousand, beside as many gets.

**What a get counts today.** A reader keeps the pages it read (R7, R11), so k gets of one leaf already copy its
path out of the file once. What they still do k times is go down: each get finds the root among what is kept,
searches it, finds the branch under it, searches that, and finds the leaf. So the count E4 moves is not pages
copied, which it must not raise, but **pages searched**: how many times a page is gone into to be searched. The
tree counts it (`Db::pages_searched`), one for each page of a get's path.

**Written before it was built** (2026-12-11, on `kernel/keys-in-one-descent`, over R17):

- **The count.** Of a tree of three levels, k keys of one leaf search 3 pages where k gets search 3k. Keys of L
  leaves under one branch search L + 2. Every key of a tree, asked for together, searches each of its pages
  once. Keys spread over the tree search no more pages than as many gets, and copy no more bytes out of the
  file than as many gets by a reader in the same state.
- **The time.** A get inside a snapshot is 1.1 to 1.3 µs here, a third of it the search of two branches, a sixth
  finding three kept pages, a third its leaf read by parts. 450 keys spread evenly over 500,000 rows lie each
  in a leaf of its own, two or so under each lowest branch: the root is searched once, a lowest branch once
  for two keys, and each leaf as a get reads it: **0.8 of a get a key**. 150 keys that lie one after another
  are in half a dozen leaves, each read whole once and searched from where the key before was found: **under
  0.2 of a get a key**. Beside LMDB, whose cursor set to a key looks first in the page it is on: not written,
  since LMDB's time for it has not been read here.

**Built.** `Db::get_many_with` in the kernel, and `Snap::get_many_with` and `Tx::get_many_with` over it: keys in
order, each answered to a closure with how many keys come before it and what is under it or none, as
`get_with` gives a value. A branch gives each child the keys under it, found by looking one key on, then two
more, then four, and halving (`cells::run_before`); one key under a page is got as a get gets it, its leaf by
parts where it may be (R13); several keys of a leaf are looked for in the leaf read whole. A write's own nodes
are gone through the same way. Keys out of order are refused with `OutOfOrder`, before a key is answered or
recorded or a page gone into; a key given twice is answered twice. A read records each key asked for.

**Read, the count** (`crates/kernel/tests/many.rs`; the paths found by reading every page of the data file,
not by the tree). Of a tree of three levels: the keys of one leaf, more than twenty, go into 3 pages together
and 3 each alone; neighbours, keys far from one another and every key of the tree go into exactly the pages on
their paths, each once. Together they copy no more pages and no more bytes out of the file than as many gets by
a reader in the same state, and a leaf with one key of the list is still read by parts. Inside a write that
holds its changed leaves as bytes, and one that holds them as rows, the answers are the write's, and forty
neighbours under a branch held in memory go into at most four pages. `cells::run_before` is held to its answer
and to its looks for every run of every length to three hundred. The count test was first run against a loop
of gets, which answered rightly and failed it. 34 mutants planted by hand, each caught, three by cases added
for them (a write's leaves held as rows, pages gone into inside a write, the looks a run is found in). Two things tried and taken out, since
no case could tell them from their absence: a branch searched from the entry the key before was under, and a
leaf from the cell the key before was at. The second is built again below, with a count that holds it.

**The time, against what was written** (E4 over every read piece in a copy never pushed, a tree of a million
rows, load 15 to 40 with other sessions' work on the machine; each of the three given keys of its own every
round, in turns; the least of rounds and the median, each the mean of two sittings, here and below):

| | Together, a key | As many gets, a key | As many gets of LMDB, a key | Of a get | Written |
| --- | --- | --- | --- | --- | --- |
| 450 keys spread over the tree | 745 ns, 860 | 917 ns, 1,025 | 1,073 ns, 1,270 | **0.81** | 0.8 |
| 150 keys one after another | 126 ns, 150 | 452 ns, 500 | 292 ns, 350 | 0.28: **missed** | under 0.2 |

A first reading gave the gets the same keys as the list and after it, and read the two as equal: the gets found
in the processor's cache what the list had just read. Each is given keys of its own since.

**Why the neighbours missed.** A get of a key next to the last is cheaper than a get far from it, 452 ns
against 917, its pages being where the last get left them, so the same leaf search is more of it; and each key
of the list is searched for among all 243 cells of its leaf, eight looks, where it is the cell after the one
before.

**A leaf's keys looked for from where the last was, written before it is built.** Of the keys of a list that
lie in one leaf, each is looked for from the cell after the one the key before was found at, or the cell it
would have been at: one cell on, then two more, then four, then by halves. A key the same as the one before is
answered as that one was and looks at nothing. The count: cells looked at (`Db::cells_looked_at`), counted for
keys asked for together. Keys that are a leaf's cells one after another look at **one cell each**, where a
search of the leaf looks at its bits, eight of 243; keys of a leaf that are not there, between cells one after
another, one each; and no list looks at more cells than twice what a search of the leaf for each key would.
The time: 150 keys one after another **45 ns a key from 126**, 0.1 of a get; keys spread over the tree no
change, each being alone in its leaf.

**Built, and read.** `cells::search_from` looks at the cell searched from, then two on, then four on from
there, and halves once it is past the key; the leaf's loop keeps where the last key was found or would have
been, and answers a key given again as it was answered. The count
(`keys_of_one_leaf_are_looked_for_from_where_the_last_was`, which failed first at 165 looks for 37 keys): the
keys of one leaf look at one cell each and two more for the leaf's one long key between; given twice each, no
more; every key of the tree, no more than one each and a fiftieth. **Keys that are not there, between cells one
after another, look at two or three each, where one was written:** the cell a key would have been at is before
the key after it, which would go one cell on, so the look at it is followed by one two on and one between.
`search_from` is held to a search's answer and to its looks from every place of every length to a hundred and
fifty. 11 more mutants, each caught, one by a case added for it: 45 in all for E4, four of them caught by cases
added after they were not.

| | Together, a key | As many gets, a key | As many gets of LMDB, a key | Of a get | Written |
| --- | --- | --- | --- | --- | --- |
| 150 keys one after another | **23 ns**, 40 at the median | 443 ns, 500 | 282 ns, 350 | **0.05**, 0.08 at the median | 45 ns, 0.1 |
| 450 keys spread over the tree | 740 ns, 845 | 918 ns, 1,010 | 1,072 ns, 1,240 | 0.81 | no change |

Better than written at the least of rounds and as written at the median: a key that is the next cell costs one
look and its closure. Of LMDB's gets the list is 0.08 for neighbours and 0.69 for keys spread over the tree. LMDB's
own way to read keys in order, a cursor set to each, has not been timed here, and is what the list is to be read
beside before it is called under LMDB's.

**LMDB's cursor set to each key, written before it is timed.** One cursor, `MDB_SET` for each key in order, is
LMDB's own way to read sorted keys. A set looks first at the leaf the cursor is on: the key against its first
key and its last, and a search of the leaf if it is between, some ten comparisons of a leaf of three hundred
rows; a key not in that leaf is searched for from the root, as a get is. Written: 150 keys one after another
**50 ns a key**, so the list at 23 ns is about half of it at the least of rounds and at it at the median; 450
keys spread over the tree what its gets take, some 1,050 ns a key, the list 0.7 of it.

**Read** (2026-12-11, three sittings of twelve seconds each, load 9 to 27 on 10 cores, the four timed in turns in
one program; each the least of rounds, a key):

| | The list | The door's gets | LMDB's gets | LMDB's cursor set to each | The list of the cursor |
| --- | --- | --- | --- | --- | --- |
| 150 keys one after another | 22 ns | 434 to 442 | 260 to 286 | 125 to 132 | **0.17** |
| 450 keys spread over the tree | 683 to 753 | 851 to 930 | 924 to 1,042 | 897 to 1,001 | **0.75** |

The cursor's neighbours missed: 50 ns was written and 125 to 132 read. A set to the next key is not ten
comparisons of the leaf it is on: it is a third to a half of a get from the root. The list is a sixth of it at
the least of rounds and a quarter at the median (38 to 41 against 152 to 156). Spread keys are as written: the
cursor takes what LMDB's gets take, less some 3%, and the list is three quarters of it. So the list is under
LMDB's own way to read sorted keys, on both.

**What is left.** A leaf that several keys of a list are in is read whole and kept, an allocation and a page
copied a leaf; R16's bytes would take that away for a reader that holds its commit. A branch is searched for
each run's first key from its first entry. `cost.keys-in-one-descent` is declared and its check is its
reviewer's.

## Telling one build from another in time

By the measurer, 2026-12-13. A count says what a piece took away. Whether a write is faster for it is a reading in
time, and three ways of taking one on a hosted runner were tried before one could be read.

**Whole rows in turns: not a reading.** Run 49102882241 ran the rows build after build, the same build more than
once. The same binary read 9 to 65 in a hundred apart between its own turns, and three of the six predictions
written for it missed. So W13, W27 and W28 are held by their counts, and their records' "in time: not read" stands:
nothing of that run says they are faster or slower.

**Pairs, one side loaded after the other: caught by its floor.** `hardwood-measure paired` (#444) has each thing of
a row done by one build and then the other and reads the median of the ratios, and reads a build against itself
first, the floor. Its first run, 49123053040, read a build against itself at a median of 0.4644 on the step, the
halves 0.3991 and 0.5317, 549 of 960 pairs beyond 2 or a half, a pair saying 0.238 of the next. **Why:** the first
side was loaded and warmed and then lay idle some thirty minutes while the second loaded, and the system had taken
its pages back. **Written and missed:** five minutes a pair of sides was written; it was 62, nearly all of it
loading, and the run was stopped at 180 minutes with one row done. Nothing of it is read.

**Four sides at once.** Every side loads at the same time and a round of the row's things is done by all and not
kept before any pair is. A second design, three sides of the build read from and one of the other, was not run: the
reviewer found that the one build's program is then in three processes and the other's in one, which a build
against itself cannot see. As it stands: two sides of each build in a ring, a1 a2 b2 b1; a thing is done along
the ring from one of the four, either way round; the three pairs that ran one straight after the other are kept.
Of eight things each of the four pairs is kept six times, three with either side first. Each build's two sides are
a floor, and each of one build's with one of the other's is read.

**What is read as another build.** A floor passes its gate where its median is within three errors of one, each half
within three of a half's, and its orders within three errors of their difference of each other; the error of a
median of n pairs is 1.2533 s / sqrt(n), s the spread written, 0.15, or by blocks of 20 where a pair says over
0.2 of the next. The other build is read past a floor only where the medians differ by more than three errors of
their difference, each reading's error by its own spread or the one written, whichever is wider. **A verdict that
was no test, found by the reviewer:** the first rule read a build as another where its median lay outside the
floor's median and halves. A build that is the same build lies outside those three 61 times in a hundred, and
outside two floors' six 30 times. By the rule as it stands the same build is read as another 3 times in a
thousand. At 960 pairs a floor and 1,920 read, a build is told from another past 2.2 in a hundred.

**What it cannot see** is said at the head of `crates/measure/src/bin/hardwood-measure/paired.rs`: each side's
files are its own, and a pair's place in the line of four is balanced and not read.

## The step's budget

`speed.step-and-reply` holds only if a step with nothing synced is faster than LMDB's at the median, and LMDB's is
0.25 to 0.34 ms. With every piece above landed the step was put at 0.32 to 0.38 ms, about level; with a commit's
pages a call each, as the steady state has them, it is 0.37 to 0.43, behind. So every part is at its
floor or the claim does not hold, and what is still loose after W1 to W6 is this:

| Part | After W1 to W6 | At its floor | By |
| --- | --- | --- | --- |
| 55 gets | 60 | 30: a page the write holds is not copied again | R7, R8 |
| 40 units | 90 | 20: a mark is a note of where the write stands | A piece to be written once W5 says what a mark holds |
| 39 pages written | 97, a call each | 41, a call a run, if a run is most of a commit; about 95 in the steady state, where a run is a page | W3, [W3a](#w3a-where-a-commits-pages-lie) |
| 25 leaves and 14 branches | 45 | 45 | W5 |
| The record, the space, begin, publishing | 30 | 30 | W1, W4, W6 |
| 43 descents for puts | 30 | 30 | W5 |
| Packing what is put (zstd) | 21 | 21 | The caller's, the same on both |

That is about 0.22 ms if a commit's pages go out in runs, and about 0.275 in the steady state, where they do not
([W3a](#w3a-where-a-commits-pages-lie)). A reply as the app writes one is 240 commits of a few
rows each, so it stands or falls on the commit of one row: 20 to 25 µs at its floor (a path of four pages changed in
place, written, a record, the space) against LMDB's 24 to 35. If the runner's reading, with everything landed, has
the step or the reply level with LMDB's and not faster, that is a finding for the user, with the reading beside it:
whether the claim's words change is theirs to decide, and nobody working from this file changes them.

## After the speed work

In this order.

1. Stage 5 passed at `daedc233`, including `tree.matches-lmdb` on Windows, the claims of
   [The bounds](#the-bounds) and the [whole run](#where-it-stands).
2. The vacuum (#194) with its plants (#210). The plan for a snapshot's cost (#195) is closed: R1, R4 and R2
   (#251) are what it planned.
3. Restore while open (`use.restore-while-open`): `Db::restored` has no simulation, and #214's checks of the
   restore's design are owed.
4. The staged joiner's invariant, written down; `replay.spares-staged-extents`, which nothing holds yet.
5. The format's specification and golden files, and a reader written from the specification alone. The claim
   `format.second-reader` is withdrawn; bringing it back is a decision, as [not-building.md](not-building.md)
   says.
6. **A load that holds a page a level.** A tree built aside keeps what each leaf it wrote is to its parent until
   it is sealed, and writes the branches then: 128 bytes a leaf in memory and as much again in the list's
   slack, 275 a leaf counted on a tree of 1,039 leaves (E1's check, `Load::held`), so a tree of 300 MB holds 10
   to 20 MB while it loads. Nothing needs the list whole: the plant names the load's extents and not its pages,
   the seal syncs and reads back by extent, and a branch may lie anywhere in what the load took. Change: a
   branch being filled for each level, written as it fills and taking its room as a leaf does; the last branch
   of a level is cut by what is left and not by the whole level. Its count, asserted where `Load::held` is
   read: what a load holds is at most the tree's height in pages and the leaf being filled, at 1 thousand
   leaves and at 100 thousand the same. Writer: the kernel's.
7. `owed.rs` tightened after #245 (pages a join alone writes, counts, plants), and the rest of plan.md's Owed by
   the stage each gates.

- **Stage 5's evidence beside the speed records** (the measurer, 2026-12-15). `open.writes-nothing` by seeded runs
  (`crates/checks/tests/unlocked.rs`): 60 of them, 527 opens, writers killed 105 times and the power lost 73, and
  each read held to the commit it opened on, to expiry or to damage, each where it is due. A put through
  the kernel's `Unlocked` had been answered, and changed what that open read next, since the commit it replayed was
  kept as a write that is open (found by these runs' writer, and held to the claim by the reviewer, #468). It is kept
  apart now: no write is open, so every change finds none, 27 kinds of it tried. The three claims of what a read costs over
  trees drawn from a seed (`crates/checks/tests/reads.rs`), what each may cost worked out from the data file's pages
  and not by the tree. And `cost.write-begins-without-a-measure` by `crates/models/src/room.rs`, which had left out
  a grow or cut refused and a take that unwound: a taker that forgets the length while it changes it is right
  through both. It is right, too, where it goes on trusting the count an unwound take left: forgetting that count is
  caution, and no property needs it. 22 plants in the kernel, each caught.

## Merged, and not right yet

Each is small, and each is somebody's to close when they are next in that file.

- The let-stand notes for crates the night does not mutate: the feed's flags that only reach, and the trim's
  `oldest + 1`. The trim is better held by a property, that it keeps no more than it must.
- The seven mutants of `sys/src/crc32c.rs` that a runner of the other kind of processor cannot compile are noted
  and not killed. A runner of each kind would kill them.
- plan.md's figures for reads are from before #251; #255 corrects them.
- The nightly workflow's concurrency group lets a scheduled run cancel one started by hand, and a gate is passed
  by naming a run started by hand.
- `crates/measure`'s `door::run` copies out the value a get finds, where LMDB points into its map. The door is
  measured doing more. It is right for the claim; say it beside any figure.

## Not this repository's

What elmdb does above the door is elmdb's plan, and two things found there cost more than anything above: a
call to the store crosses to an owner thread and back for each get (5 to 10 µs each), and each read of the engine
is a snapshot of its own (a thread opened is 150 to 450 of them). Neither is fixed here. What they ask of the
door is in #204 and plan.md's "What elmdb asks of the door": a snapshot that many reads share is there already, and
R1 and R4 are what make one cheap. What it has asked for here is [What elmdb asks](#what-elmdb-asks).

## Landed

- R2, the checksum eight bytes at a step: #251.
- R1, a read that takes no ownership of the store: #270.
- W3, one cut, one checksum a page and one write a run: #322.
- W4, a write that begins without listing the directory: #324.
