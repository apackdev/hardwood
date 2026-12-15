# speed.step-and-reply-unsynced

The step and the streamed reply, as their exemplars and with nothing synced, take no more than two and a half times LMDB's baselines for them.

**Reading: A step of 10 handlers, nothing synced 989.2 µs on the door against 559.0 µs on LMDB (1.77 of LMDB's); A step of 10 handlers, made durable 3.78 ms on the door against 7.62 ms on LMDB (0.50 of LMDB's); A reply as the app writes one, nothing synced 272.40 ms on the door against 153.15 ms on LMDB (1.78 of LMDB's); A reply as the app writes one, made durable at every flush 477.75 ms on the door against 1.89 s on LMDB (0.25 of LMDB's); A reply appended to, nothing synced 5.19 s on the door against 2.95 s on LMDB (1.76 of LMDB's); A reply appended to, made durable at every flush 5.51 s on the door against 19.19 s on LMDB (0.29 of LMDB's). A reply of 240 flushes as the exemplar writes one, each an append and nothing else, took 24.83 ms on the door, and 185.74 ms made durable at every flush.**

| | |
| --- | --- |
| What was timed | On each, what `baseline.step` and `baseline.streamed-reply` read of LMDB: what elmdb v2 asks of LMDB for a step of 10 handlers in three nested units, and for each flush of a reply of 240 as the app writes one and appended to, each made by the trace and planned once before the clock starts, and the same plan run on both. On the door each of elmdb's databases is a tree under its name and each child transaction a nested unit (`crates/measure/src/door.rs`). A step is timed from beginning its write to its commit, and made durable to the return of what makes it durable: on LMDB elmdb's seal of a strict commit, on the door `Db::wait_durable`. A reply is the sum of its flushes; the commit that makes the message is not timed. Each is timed with the other at rest, since what one leaves for the system to write back, and its checkpoints, otherwise fall in the other's time (`docs/track.md`, W16): a row is run in two halves, the first whole on LMDB and then whole on the door, the second on the door and then on LMDB, and before each of the four passes both are synced whole, off the clock (`crates/measure/src/passes.rs`). 200 steps are kept of each row, the first 20 of each pass left out, and 6 replies, the first 1 of each pass left out. The first row is run once whole before it and not kept, each store coming slow from the load for longer than a pass's settling. The exemplar's reply is the door's alone: a message's text appended to with what arrived at each flush, of 40 to 120 bytes |
| Asked | elmdb at `3d2793da`, as `baseline.step` and `baseline.streamed-reply` follow it; `Shape::APACK`, seed 0x68617264776f6f64 |
| The exemplar's reply | Appended to, nothing synced: 24.83 ms at the median, 41.13 ms for nine in ten, 41.13 ms at most. Made durable at every flush: 185.74 ms at the median, 224.05 ms for nine in ten, 224.05 ms at most |
| The data files | Each is held as well: a door faster than LMDB that grows its file without bound is not the store the claim is of. LMDB's `data.mdb` and the door's `data`, read after the load is made durable and after the steps: the door's no longer than LMDB's and a quarter of it, and what the steps grew it by no more than they grew LMDB's, a quarter of LMDB's besides, and 16 MiB |
| Program | `hardwood-measure`, in `crates/measure` |
| The door | `hardwood`, in `crates/hardwood`, opened with no options: every sync it makes is made |
| LMDB | `lmdb-master-sys` 0.2.6, opened `MDB_NOTLS`, `MDB_NOSYNC`, `MDB_NORDAHEAD`; pages of 16384 bytes, which it takes from the system |
| Command | `cargo run --release -p hardwood-measure -- speed-step-and-reply-unsynced --record` |
| Commit | `4658e11` |
| Machine | Apple M1 (Virtual), VirtualMac2,1; a runner hosted by GitHub, image `macos26`: a virtual machine, whose disk is its host's to flush and whose neighbours are not in the load below |
| System | macOS 26.7.3 (25G342) |
| Volume | /dev/disk2s5 (apfs) |
| Load | 0.67, 2.68, 5.05 over the last 1, 5 and 15 minutes, on 3 cores |
| Read | 2026-12-15 |
| A step of 10 handlers, nothing synced | The door: 989.2 µs at the median, 1.53 ms for nine in ten, 9.25 ms at most. LMDB: 559.0 µs at the median, 1.42 ms for nine in ten, 2.24 ms at most. It holds. |
| A step of 10 handlers, made durable | The door: 3.78 ms at the median, 4.79 ms for nine in ten, 20.07 ms at most. LMDB: 7.62 ms at the median, 11.99 ms for nine in ten, 24.00 ms at most. Not held to this claim. |
| A reply as the app writes one, nothing synced | The door: 272.40 ms at the median, 297.70 ms for nine in ten, 297.70 ms at most. LMDB: 153.15 ms at the median, 176.24 ms for nine in ten, 176.24 ms at most. It holds. |
| A reply as the app writes one, made durable at every flush | The door: 477.75 ms at the median, 657.74 ms for nine in ten, 657.74 ms at most. LMDB: 1.89 s at the median, 2.38 s for nine in ten, 2.38 s at most. Not held to this claim. |
| A reply appended to, nothing synced | The door: 5.19 s at the median, 7.13 s for nine in ten, 7.13 s at most. LMDB: 2.95 s at the median, 3.29 s for nine in ten, 3.29 s at most. It holds. |
| A reply appended to, made durable at every flush | The door: 5.51 s at the median, 5.87 s for nine in ten, 5.87 s at most. LMDB: 19.19 s at the median, 19.55 s for nine in ten, 19.55 s at most. Not held to this claim. |
| The data file after the load | The door: 1351352320 bytes. LMDB: 1387528192 bytes. It holds. |
| The data file after 720 steps | The door: 1351352320 bytes. LMDB: 1387528192 bytes. It holds. |
| What 720 steps grew the data file by | The door: 0 bytes. LMDB: 0 bytes. It holds. |

This is the same calls on both, under the same clock: what elmdb v2 asks of LMDB, asked of the door. It is the store against the store, and elmdb's own work above it is on neither. Each figure of the claim is held to it by its median, the door's no more than 2.5 times LMDB's; the spread is in its row. The rows the claim is not of are read by the same run and are another record's to hold. The exemplar's reply writes less than either lowering, since it keeps no index on the text and sets nothing whole, so it is not held to the claim here: it is the reply as a caller on the door would write one, beside what the same work costs on both.
