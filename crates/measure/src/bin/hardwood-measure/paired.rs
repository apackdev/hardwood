//! Two builds of the door timed pair by pair on a row of `speed-step-and-reply` (`hardwood_measure::paired`).
//!
//! `hardwood-measure paired <a> <b> <row> <pairs>` starts the program at `<a>` and the program at `<b>`, each a
//! `hardwood-measure` and each as a side, and has them take turns. `hardwood-measure paired-side <row> <dir>` is a
//! side: it makes a database of its own under `<dir>`, loads the trace's file, warms, and then for each line it
//! reads does the next thing of the row and says how long that took. A last argument of `small` to either makes the
//! file a hundredth of its size, for a trial of the measure itself: what it prints then is no reading.
//!
//! What it is: the door against the door. LMDB is not timed, and a side opens an LMDB only because elmdb's lowering
//! plans in one; nothing is written to it. Each thing is a commit: a step for `step`, and a flush of a reply for
//! `app` (as the app writes one) and `appended`. Both sides are asked the same things, made from the same seed, and
//! the driver stops if what one says it was asked is not what the other says. Nothing is synced.
//!
//! What it cannot see, which a reading by it has to say:
//! - A checkpoint falls in the same commit on both sides only while both write the same pages. Where a build
//!   changes what is written they drift, and such pairs are among those counted beyond 2 or a half. The pairs
//!   printed say where each side's journal grew shorter, which is where it took one.
//! - Each side has files of its own, laid where the system put them. Two sides of one build differ so too, and are
//!   the floor.
//! - What a side wrote and did not sync, the system writes back while the other is timed. The door itself does
//!   nothing off the caller's thread. Two sides of one build leave each other the same, and are the floor.
//! - A row made durable: a sync's time is the host's.

use hardwood_measure::paired::{self, Pair};

/// The first argument of a process started as a side.
pub const SIDE: &str = "paired-side";
/// The last argument of either where the trace's file is a hundredth of its size: a trial, and no reading.
pub const SMALL: &str = "small";
/// The first argument of the reading of what drivers printed.
pub const READ: &str = "paired-read";
/// The first argument of the driver.
pub const DRIVER: &str = "paired";

#[cfg(not(unix))]
pub fn side(_: &str, _: &std::path::Path, _: bool) -> Result<(), String> {
    Err(format!("{}the lowering it plans by is built on macOS and Linux", crate::NOT_HERE))
}

#[cfg(not(unix))]
pub fn drive(_: &[&str]) -> Result<(), String> {
    Err(format!("{}the lowering it plans by is built on macOS and Linux", crate::NOT_HERE))
}

#[cfg(unix)]
pub use unix::{drive, side};

/// The pairs a driver printed into the file at `path`.
fn printed(path: &str) -> Result<Vec<Pair>, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let mut pairs = Vec::new();
    for line in text.lines().filter_map(|line| line.strip_prefix("PAIR ")) {
        let words: Vec<&str> = line.split(' ').collect();
        let pair = match words[..] {
            [_, a, b, first, ..] => {
                a.parse().ok().zip(b.parse().ok()).map(|(a, b)| Pair { a, b, a_first: first == "a" })
            }
            _ => None,
        };
        pairs.push(pair.ok_or_else(|| format!("{path}: `{line}` is not a pair"))?);
    }
    Ok(pairs)
}

/// `hardwood-measure paired-read <a against b> <a against itself>...`: from what drivers printed, whether `b` is
/// read as another build than `a`, which it is only past everything `a` against itself gave, and by how much.
pub fn read(args: &[&str]) -> Result<(), String> {
    let [against, itself @ ..] = args else {
        return Err("hardwood-measure paired-read <a against b> <a against itself>...".to_string());
    };
    let reading = paired::read(&printed(against)?).ok_or_else(|| format!("{against}: no pair is in it"))?;
    let mut floor = Vec::new();
    for path in itself {
        let of_itself = paired::read(&printed(path)?).ok_or_else(|| format!("{path}: no pair is in it"))?;
        match paired::gate(&of_itself).as_slice() {
            [] => {}
            failings => println!("FLOOR {path} is NOT as written: {}", failings.join("; ")),
        }
        println!(
            "FLOOR {path}: median {:.4}, halves {:.4} and {:.4}",
            of_itself.median, of_itself.halves[0], of_itself.halves[1]
        );
        floor.push(of_itself);
    }
    match paired::clears(&floor, reading.median) {
        Some(by) => println!("CLEARS b over a is {:.4}, past the floor by {by:+.4}", reading.median),
        None => println!("WITHIN b over a is {:.4}, within the floor: not read as another build", reading.median),
    }
    Ok(())
}

#[cfg(unix)]
mod unix {
    use std::collections::VecDeque;
    use std::io::{self, BufRead, BufReader, Write};
    use std::path::Path;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
    use std::time::Instant;
    use std::{fs, thread};

    use hardwood::Db;
    use hardwood_measure::door;
    use hardwood_measure::elmdb_v2::{ElmdbV2, Plan};
    use hardwood_measure::lmdb::Env;
    use hardwood_measure::paired::{self, Pair, Reading};
    use hardwood_measure::trace::{Shape, Trace};

    use super::SIDE;

    /// How many steps a side runs before anything else, as `speed-step-and-reply` runs its first row whole and
    /// unkept: each store comes slow from the load.
    const WARMING_STEPS: usize = 240;
    /// How many replies a side of a reply's row runs whole before it says it is warm.
    const WARMING_REPLIES: usize = 1;
    /// How many pairs at the head of a run are made and not kept.
    const DROPPED: usize = 20;

    fn failed(error: impl std::fmt::Display) -> String {
        error.to_string()
    }

    /// The things of a row, each a plan made before its clock starts: for a reply's row, the commit that makes a
    /// message is run when its reply begins, and not timed.
    struct Things<'env> {
        row: Row,
        trace: Trace,
        elmdb: ElmdbV2<'env>,
        flushes: VecDeque<Plan>,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Row {
        Step,
        App,
        Appended,
    }

    impl Row {
        fn named(name: &str) -> Result<Row, String> {
            match name {
                "step" => Ok(Row::Step),
                "app" => Ok(Row::App),
                "appended" => Ok(Row::Appended),
                other => Err(format!("`{other}` is not a row: step, app or appended")),
            }
        }
    }

    impl Things<'_> {
        fn next(&mut self, db: &Db) -> io::Result<Plan> {
            if self.row == Row::Step {
                return self.elmdb.plan(&self.trace.step());
            }
            if let Some(flush) = self.flushes.pop_front() {
                return Ok(flush);
            }
            let commits = if self.row == Row::App {
                self.trace.streamed_reply_as_the_app_writes_it()
            } else {
                self.trace.streamed_reply()
            };
            let mut plans =
                commits.iter().map(|commit| self.elmdb.plan(commit)).collect::<io::Result<VecDeque<_>>>()?;
            let message = plans.pop_front().ok_or_else(|| io::Error::other("a reply of no commits"))?;
            door::run(db, &message)?;
            self.flushes = plans;
            self.flushes.pop_front().ok_or_else(|| io::Error::other("a reply of no flushes"))
        }
    }

    /// How long everything beside the data file is: the journal, which grows shorter where a checkpoint trims it.
    fn beside(dir: &Path) -> io::Result<u64> {
        let mut bytes = 0;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_name() != "data" {
                bytes += entry.metadata()?.len();
            }
        }
        Ok(bytes)
    }

    fn synced_whole(dir: &Path) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_file() {
                fs::File::open(&path)?.sync_all()?;
            }
        }
        Ok(())
    }

    pub fn side(row: &str, dir: &Path, small: bool) -> Result<(), String> {
        let row = Row::named(row)?;
        let _ = fs::remove_dir_all(dir);
        let (lmdb_dir, door_dir) = (dir.join("lmdb"), dir.join("door"));
        fs::create_dir_all(&lmdb_dir).map_err(failed)?;
        fs::create_dir_all(&door_dir).map_err(failed)?;
        let shape = if small { Shape::SMALL } else { Shape::APACK };
        let env = Env::open(&lmdb_dir).map_err(failed)?;
        let db = Db::open(&door_dir).map_err(failed)?;
        let mut things = Things {
            row,
            trace: Trace::new(shape),
            elmdb: ElmdbV2::open(&env, shape.text_indexed).map_err(failed)?,
            flushes: VecDeque::new(),
        };
        for commit in things.trace.load() {
            let plan = things.elmdb.plan_of_a_load(&commit).map_err(failed)?;
            door::run(&db, &plan).map_err(failed)?;
        }
        // A trial warms by a twentieth: it is of the taking of turns, and no time it prints is read.
        for _ in 0..if small { WARMING_STEPS / 20 } else { WARMING_STEPS } {
            let plan = things.elmdb.plan(&things.trace.step()).map_err(failed)?;
            door::run(&db, &plan).map_err(failed)?;
        }
        if row != Row::Step {
            for _ in 0..WARMING_REPLIES * shape.reply_flushes as usize {
                let plan = things.next(&db).map_err(failed)?;
                door::run(&db, &plan).map_err(failed)?;
            }
        }
        // At rest before the first pair: nothing it has written is left for the system to write back.
        db.wait_durable(db.committed()).map_err(failed)?;
        synced_whole(&door_dir).map_err(failed)?;

        let (hears, mut says) = (io::stdin().lock(), io::stdout().lock());
        writeln!(says, "warm").and_then(|()| says.flush()).map_err(failed)?;
        for line in hears.lines() {
            line.map_err(failed)?;
            let plan = things.next(&db).map_err(failed)?;
            let counts = plan.counts();
            let asked = counts.children + counts.gets + counts.puts + counts.deletes + counts.walks;
            let began = Instant::now();
            door::run(&db, &plan).map_err(failed)?;
            let took = began.elapsed().as_nanos();
            let journal = beside(&door_dir).map_err(failed)?;
            writeln!(says, "{took} {asked} {} {journal}", counts.put_bytes)
                .and_then(|()| says.flush())
                .map_err(failed)?;
        }
        drop(db);
        drop(things);
        drop(env);
        let _ = fs::remove_dir_all(dir);
        Ok(())
    }

    /// A side: the process, and what it hears and says.
    struct Side {
        process: Child,
        hears: Option<ChildStdin>,
        says: BufReader<ChildStdout>,
        journal: u64,
    }

    /// What a side said of one thing it did.
    struct Did {
        nanos: u64,
        asked: (u64, u64),
        /// Whether its journal is shorter than it was after the thing before.
        checkpointed: bool,
    }

    impl Side {
        fn start(program: &str, row: &str, dir: &Path, small: bool) -> io::Result<Side> {
            let mut process = Command::new(program)
                .arg(SIDE)
                .arg(row)
                .arg(dir)
                .args(small.then_some(super::SMALL))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let says = BufReader::new(process.stdout.take().expect("its output is piped"));
            let hears = process.stdin.take();
            let mut side = Side { process, hears, says, journal: 0 };
            let said = side.said()?;
            if said != "warm" {
                return Err(io::Error::other(format!(
                    "`{program}` as a side said `{said}` where it would say it is warm"
                )));
            }
            Ok(side)
        }

        fn said(&mut self) -> io::Result<String> {
            let mut said = String::new();
            self.says.read_line(&mut said)?;
            Ok(said.trim().to_string())
        }

        fn does(&mut self) -> io::Result<Did> {
            let hears = self.hears.as_mut().expect("it is not ended");
            writeln!(hears, "next").and_then(|()| hears.flush())?;
            let said = self.said()?;
            let numbers: Vec<u64> = said.split(' ').filter_map(|number| number.parse().ok()).collect();
            let [nanos, asked, put, journal] = numbers[..] else {
                return Err(io::Error::other(format!("a side said `{said}`")));
            };
            let checkpointed = journal < self.journal;
            self.journal = journal;
            Ok(Did { nanos, asked: (asked, put), checkpointed })
        }

        /// End it: it stops at the end of what it hears. If it does not, it is stopped by its own handle.
        fn end(mut self) {
            drop(self.hears.take());
            if self.process.wait().is_err() {
                let _ = self.process.kill();
            }
        }
    }

    fn said(what: &str, reading: &Reading) -> String {
        format!(
            "{what}: {} pairs, median {:.4}; halves {:.4} and {:.4}; a first {:.4}, b first {:.4}; two in three within \
             {:.4}; {} beyond 2 or a half; a pair says {:.3} of the next; {} blocks",
            reading.pairs,
            reading.median,
            reading.halves[0],
            reading.halves[1],
            reading.a_first,
            reading.b_first,
            reading.spread,
            reading.beyond,
            reading.follows,
            reading.blocks.len()
        )
    }

    pub fn drive(args: &[&str]) -> Result<(), String> {
        let (args, small) = match args {
            [args @ .., small] if *small == super::SMALL => (args, true),
            args => (args, false),
        };
        let [a, b, row, count] = args else {
            return Err("hardwood-measure paired <a> <b> <row> <pairs> [small]".to_string());
        };
        Row::named(row)?;
        let count: usize = count.parse().map_err(|_| format!("`{count}` is not a number of pairs"))?;
        let under = std::env::temp_dir().join(format!("hardwood-paired-{}", std::process::id()));
        // One is warm, and at rest, before the other starts.
        let mut side_a = Side::start(a, row, &under.join("a"), small).map_err(failed)?;
        let mut side_b = Side::start(b, row, &under.join("b"), small).map_err(failed)?;
        // What the second left unsynced as it warmed is synced by its own rest; a moment for both to be still.
        thread::sleep(std::time::Duration::from_secs(if small { 0 } else { 2 }));

        let mut pairs = Vec::with_capacity(count);
        let mut heavy = Vec::with_capacity(count);
        let mut ran = || -> io::Result<()> {
            for at in 0..DROPPED + count {
                let a_first = at % 2 == 0;
                let (did_a, did_b) = if a_first {
                    let did_a = side_a.does()?;
                    (did_a, side_b.does()?)
                } else {
                    let did_b = side_b.does()?;
                    (side_a.does()?, did_b)
                };
                if did_a.asked != did_b.asked {
                    return Err(io::Error::other(format!(
                        "pair {at}: one side was asked {:?} and the other {:?}",
                        did_a.asked, did_b.asked
                    )));
                }
                if at >= DROPPED {
                    println!(
                        "PAIR {} {} {} {} {} {}{}",
                        at - DROPPED,
                        did_a.nanos,
                        did_b.nanos,
                        if a_first { "a" } else { "b" },
                        did_a.asked.0,
                        if did_a.checkpointed { "A" } else { "-" },
                        if did_b.checkpointed { "B" } else { "-" },
                    );
                    pairs.push(Pair { a: did_a.nanos, b: did_b.nanos, a_first });
                    heavy.push(did_a.asked.0);
                }
            }
            Ok(())
        };
        let ran = ran();
        side_a.end();
        side_b.end();
        let _ = fs::remove_dir_all(&under);
        ran.map_err(failed)?;

        let reading = paired::read(&pairs).ok_or("no pair was timed")?;
        if small {
            println!("READ {row} the trace's file at a hundredth of its size: a trial of the measure, and no reading");
        }
        println!("READ {row} {}", said("every pair", &reading));
        // The things that ask much more than most: of a reply as the app writes one, the flushes that fold.
        let mut sorted = heavy.clone();
        sorted.sort_unstable();
        let most = sorted[sorted.len() / 2] * 2;
        let of = |much: bool| -> Vec<Pair> {
            pairs.iter().zip(&heavy).filter(|(_, asked)| (**asked > most) == much).map(|(pair, _)| *pair).collect()
        };
        if let (Some(much), Some(rest)) = (paired::read(&of(true)), paired::read(&of(false))) {
            println!("READ {row} {}", said("the pairs asked over twice what most are", &much));
            println!("READ {row} {}", said("the rest", &rest));
        }
        if a == b {
            match paired::gate(&reading).as_slice() {
                [] => println!("READ {row} a build against itself: as near to one as was written"),
                failings => println!("READ {row} a build against itself is NOT as written: {}", failings.join("; ")),
            }
        }
        Ok(())
    }
}
