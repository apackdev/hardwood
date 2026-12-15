# speed.step-and-reply-durable

The step and the streamed reply, as their exemplars and each made durable, are faster than LMDB's baselines for them.

**Reading: A step of 10 handlers, nothing synced 1.48 ms on the door against 903.8 µs on LMDB (1.64 of LMDB's); A step of 10 handlers, made durable 2.25 ms on the door against 7.02 ms on LMDB (0.32 of LMDB's); A reply as the app writes one, nothing synced 328.13 ms on the door against 189.12 ms on LMDB (1.74 of LMDB's); A reply as the app writes one, made durable at every flush 584.38 ms on the door against 3.42 s on LMDB (0.17 of LMDB's); A reply appended to, nothing synced 6.48 s on the door against 3.63 s on LMDB (1.79 of LMDB's); A reply appended to, made durable at every flush 7.55 s on the door against 31.14 s on LMDB (0.24 of LMDB's). A reply of 240 flushes as the exemplar writes one, each an append and nothing else, took 28.36 ms on the door, and 202.42 ms made durable at every flush.**

| | |
| --- | --- |
| What was timed | On each, what `baseline.step` and `baseline.streamed-reply` read of LMDB: what elmdb v2 asks of LMDB for a step of 10 handlers in three nested units, and for each flush of a reply of 240 as the app writes one and appended to, each made by the trace and planned once before the clock starts, and the same plan run on both. On the door each of elmdb's databases is a tree under its name and each child transaction a nested unit (`crates/measure/src/door.rs`). A step is timed from beginning its write to its commit, and made durable to the return of what makes it durable: on LMDB elmdb's seal of a strict commit, on the door `Db::wait_durable`. A reply is the sum of its flushes; the commit that makes the message is not timed. Each is timed with the other at rest, since what one leaves for the system to write back, and its checkpoints, otherwise fall in the other's time (`docs/track.md`, W16): a row is run in two halves, the first whole on LMDB and then whole on the door, the second on the door and then on LMDB, and before each of the four passes both are synced whole, off the clock (`crates/measure/src/passes.rs`). 200 steps are kept of each row, the first 20 of each pass left out, and 6 replies, the first 1 of each pass left out. The first row is run once whole before it and not kept, each store coming slow from the load for longer than a pass's settling. The exemplar's reply is the door's alone: a message's text appended to with what arrived at each flush, of 40 to 120 bytes |
| Asked | elmdb at `3d2793da`, as `baseline.step` and `baseline.streamed-reply` follow it; `Shape::APACK`, seed 0x68617264776f6f64 |
| The exemplar's reply | Appended to, nothing synced: 28.36 ms at the median, 50.55 ms for nine in ten, 50.55 ms at most. Made durable at every flush: 202.42 ms at the median, 247.39 ms for nine in ten, 247.39 ms at most |
| The data files | Each is held as well: a door faster than LMDB that grows its file without bound is not the store the claim is of. LMDB's `data.mdb` and the door's `data`, read after the load is made durable and after the steps: the door's no longer than LMDB's and a quarter of it, and what the steps grew it by no more than they grew LMDB's, a quarter of LMDB's besides, and 16 MiB |
| Program | `hardwood-measure`, in `crates/measure` |
| The door | `hardwood`, in `crates/hardwood`, opened with no options: every sync it makes is made |
| LMDB | `lmdb-master-sys` 0.2.6, opened `MDB_NOTLS`, `MDB_NOSYNC`, `MDB_NORDAHEAD`; pages of 16384 bytes, which it takes from the system |
| Command | `cargo run --release -p hardwood-measure -- speed-step-and-reply-durable --record` |
| Commit | `4658e11` |
| Machine | Apple M1 (Virtual), VirtualMac2,1; a runner hosted by GitHub, image `macos26`: a virtual machine, whose disk is its host's to flush and whose neighbours are not in the load below |
| System | macOS 26.7.3 (25G342) |
| Volume | /dev/disk2s5 (apfs) |
| Load | 0.72, 6.31, 8.21 over the last 1, 5 and 15 minutes, on 3 cores |
| Read | 2026-12-15 |
| A step of 10 handlers, nothing synced | The door: 1.48 ms at the median, 2.32 ms for nine in ten, 6.22 ms at most. LMDB: 903.8 µs at the median, 2.70 ms for nine in ten, 7.08 ms at most. Not held to this claim. |
| A step of 10 handlers, made durable | The door: 2.25 ms at the median, 3.79 ms for nine in ten, 13.20 ms at most. LMDB: 7.02 ms at the median, 13.47 ms for nine in ten, 27.52 ms at most. It holds. |
| A reply as the app writes one, nothing synced | The door: 328.13 ms at the median, 366.73 ms for nine in ten, 366.73 ms at most. LMDB: 189.12 ms at the median, 273.45 ms for nine in ten, 273.45 ms at most. Not held to this claim. |
| A reply as the app writes one, made durable at every flush | The door: 584.38 ms at the median, 649.19 ms for nine in ten, 649.19 ms at most. LMDB: 3.42 s at the median, 7.68 s for nine in ten, 7.68 s at most. It holds. |
| A reply appended to, nothing synced | The door: 6.48 s at the median, 10.76 s for nine in ten, 10.76 s at most. LMDB: 3.63 s at the median, 4.53 s for nine in ten, 4.53 s at most. Not held to this claim. |
| A reply appended to, made durable at every flush | The door: 7.55 s at the median, 8.67 s for nine in ten, 8.67 s at most. LMDB: 31.14 s at the median, 80.82 s for nine in ten, 80.82 s at most. It holds. |
| The data file after the load | The door: 1351352320 bytes. LMDB: 1387528192 bytes. It holds. |
| The data file after 720 steps | The door: 1351352320 bytes. LMDB: 1387528192 bytes. It holds. |
| What 720 steps grew the data file by | The door: 0 bytes. LMDB: 0 bytes. It holds. |

This is the same calls on both, under the same clock: what elmdb v2 asks of LMDB, asked of the door. It is the store against the store, and elmdb's own work above it is on neither. Each figure of the claim is held to it by its median, the door's less than LMDB's; the spread is in its row. The rows the claim is not of are read by the same run and are another record's to hold. The exemplar's reply writes less than either lowering, since it keeps no index on the text and sets nothing whole, so it is not held to the claim here: it is the reply as a caller on the door would write one, beside what the same work costs on both.
