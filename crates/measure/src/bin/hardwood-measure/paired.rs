//! Two builds of the door timed pair by pair on the rows of `speed-step-and-reply` (`hardwood_measure::paired`).
//!
//! `hardwood-measure paired <a> <b> <rows> <pairs>` starts four sides, each a `hardwood-measure` with a database
//! of its own: two of the program at `<a>` and two of the program at `<b>`. For each row of `<rows>` (`step`,
//! `app`, `appended`, with commas between) every thing of the row is done by all four, one after another. The two
//! of `<a>` make a pair that is a build against itself, and so do the two of `<b>`: the floors. Each of `<a>`'s
//! with one of `<b>`'s makes a pair that is read. So the floors are of the very stretch of the machine the reading
//! is of, and neither build has more processes than the other sharing its program's pages.
//! `hardwood-measure paired-side <dir>` is a side: it loads the trace's file and then does, for each line it reads,
//! the next thing of the row the line names, and says how long that took. A last argument of `small` to either
//! makes the file a hundredth of its size, for a trial of the measure itself: what it prints then is no reading.
//!
//! What it is: the door against the door. LMDB is not timed, and a side opens an LMDB only because elmdb's lowering
//! plans in one; nothing is written to it. Each thing is a commit: a step for `step`, and a flush of a reply for
//! `app` (as the app writes one) and `appended`. All four sides are asked the same things, made from the same seed,
//! in the same order through every row, and the driver stops if what one says it was asked is not what another
//! says. Nothing is synced but between rows, off the clock.
//!
//! How the sides are kept alike, the first run of this having had them not (run 49123053040: one side was loaded
//! and warmed, and then lay still for the half hour the other took to load, which pushed its pages out of the
//! system's cache; a build against itself read 0.46). The four load at once. None is warmed alone: before the pairs
//! of a row, a round of the row's things is done by all four in turn and not kept. The four are a ring, a1 a2 b2 b1,
//! in which each is next to the other of its build and to one of the other build; a thing is done along the ring
//! from one of the four, one way round or the other, so three of the ring's four pairs are of sides that ran one
//! straight after the other, and those are the pairs kept of it. Over eight things each side is in each place twice,
//! and each pair is kept six times, three with either side first.
//!
//! What it cannot see, which a reading by it has to say:
//! - A checkpoint falls in the same commit on two sides only while both write the same pages. Where a build
//!   changes what is written they drift, and such pairs are among those counted beyond 2 or a half. The pairs
//!   printed say where each side's journal grew shorter, which is where it took one.
//! - Whether the first two of a thing's four run unlike the last two: each pair is in each place as often, which
//!   balances it and leaves it in the spread. The pairs printed end with the place, 0, 1 or 2, for a reading of it.
//! - Each side has files of its own, laid where the system put them. A floor's two sides differ so too.
//! - What a side wrote and did not sync, the system writes back while the others are timed. The door itself does
//!   nothing off the caller's thread. A floor's two sides leave each other the same.
//! - A side lies still through three others' turns between its own, where a caller's commits follow each other.
//! - A row made durable: a sync's time is the host's.

use hardwood_measure::paired::{self, Pair, Reading};

/// The first argument of a process started as a side.
pub const SIDE: &str = "paired-side";
/// The last argument of either where the trace's file is a hundredth of its size: a trial, and no reading.
pub const SMALL: &str = "small";
/// The first argument of the reading of what a driver printed.
pub const READ: &str = "paired-read";
/// The first argument of the driver.
pub const DRIVER: &str = "paired";

/// The rows there are.
const ROWS: [&str; 3] = ["step", "app", "appended"];

#[cfg(not(unix))]
pub fn side(_: &std::path::Path, _: bool) -> Result<(), String> {
    Err(format!("{}the lowering it plans by is built on macOS and Linux", crate::NOT_HERE))
}

#[cfg(not(unix))]
pub fn drive(_: &[&str]) -> Result<(), String> {
    Err(format!("{}the lowering it plans by is built on macOS and Linux", crate::NOT_HERE))
}

#[cfg(unix)]
pub use unix::{drive, side};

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

/// A pair, and how much the thing it is of asked for.
type Asked = (Pair, u64);

/// What the pairs of a row say, printed: each floor, what is read, the things that ask much more than most apart,
/// and whether the other build is read as another, which it is only past both floors, and by how much.
fn judged(row: &str, floors: [&[Asked]; 2], read: &[Asked]) -> Result<(), String> {
    // The things that ask over twice what most do: of a reply as the app writes one, the flushes that fold.
    let mut sorted: Vec<u64> = read.iter().map(|(_, asked)| *asked).collect();
    sorted.sort_unstable();
    let most = sorted.get(sorted.len() / 2).copied().unwrap_or(0) * 2;
    let of = |pairs: &[Asked], much: Option<bool>| -> Option<Reading> {
        let kept = pairs.iter().filter(|(_, asked)| much.is_none_or(|much| (*asked > most) == much));
        paired::read(&kept.map(|(pair, _)| *pair).collect::<Vec<Pair>>())
    };
    let mut every = true;
    for (what, much) in
        [("every pair", None), ("asked over twice what most are", Some(true)), ("the rest", Some(false))]
    {
        let (Some(of_a), Some(of_b), Some(of_read)) = (of(floors[0], much), of(floors[1], much), of(read, much)) else {
            if every {
                return Err(format!("{row}: a pair of sides was never timed"));
            }
            continue;
        };
        every = false;
        println!("READ {row} {what} {}", said("a against itself", &of_a));
        println!("READ {row} {what} {}", said("b against itself", &of_b));
        println!("READ {row} {what} {}", said("a against b", &of_read));
        match paired::taken(&[of_a, of_b], &of_read) {
            Ok(Some(by)) => {
                println!("CLEARS {row} {what}: b over a is {:.4}, past what tells it by {by:+.4}", of_read.median)
            }
            Ok(None) => {
                println!("WITHIN {row} {what}: b over a is {:.4}, not told from a build against itself", of_read.median)
            }
            Err(why) => println!("NOT TAKEN {row} {what}: b over a reads {:.4}: {}", of_read.median, why.join("; ")),
        }
    }
    Ok(())
}

/// `hardwood-measure paired-read <log>`: what the pairs a driver printed into the file say, row by row, as the
/// driver said it.
pub fn read(args: &[&str]) -> Result<(), String> {
    let [path] = args else {
        return Err("hardwood-measure paired-read <log>".to_string());
    };
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let mut found = false;
    for row in ROWS {
        let (mut of_a, mut of_b, mut read) = (Vec::new(), Vec::new(), Vec::new());
        for line in text.lines().filter_map(|line| line.split_once("PAIR ").map(|(_, pair)| pair)) {
            let words: Vec<&str> = line.split(' ').collect();
            let [of_row, which, _, a, b, first, much, ..] = words[..] else {
                return Err(format!("{path}: `{line}` is not a pair"));
            };
            if of_row != row {
                continue;
            }
            let numbers = a.parse().ok().zip(b.parse().ok()).zip(much.parse::<u64>().ok());
            let ((a, b), much) = numbers.ok_or_else(|| format!("{path}: `{line}` is not a pair"))?;
            let pair = (Pair { a, b, a_first: first == "a" }, much);
            match which {
                "floor-a" => of_a.push(pair),
                "floor-b" => of_b.push(pair),
                "read" => read.push(pair),
                _ => return Err(format!("{path}: `{line}` is not a pair")),
            }
        }
        if !of_a.is_empty() || !of_b.is_empty() || !read.is_empty() {
            found = true;
            judged(row, [&of_a, &of_b], &read)?;
        }
    }
    if found { Ok(()) } else { Err(format!("{path}: no pair is in it")) }
}

#[cfg(unix)]
mod unix {
    use std::collections::VecDeque;
    use std::fs;
    use std::io::{self, BufRead, BufReader, Write};
    use std::path::Path;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
    use std::time::Instant;

    use hardwood::Db;
    use hardwood_measure::door;
    use hardwood_measure::elmdb_v2::{ElmdbV2, Plan};
    use hardwood_measure::lmdb::Env;
    use hardwood_measure::paired::Pair;
    use hardwood_measure::trace::{Shape, Trace};

    use super::{ROWS, SIDE, SMALL, judged};

    /// How many things of a row all four sides do in turn before any pair of it is kept: the steps
    /// `speed-step-and-reply` runs unkept, each store coming slow from the load, and a whole reply.
    const ROUND: usize = 240;
    /// The word a side does nothing for but sync everything it has written.
    const REST: &str = "rest";

    fn failed(error: impl std::fmt::Display) -> String {
        error.to_string()
    }

    /// The things of the rows, each a plan made before its clock starts: for a reply's row, the commit that makes
    /// a message is run when its reply begins, and not timed.
    struct Things<'env> {
        trace: Trace,
        elmdb: ElmdbV2<'env>,
        /// What is left of the reply being written as the app writes one, and of the one appended to.
        flushes: [VecDeque<Plan>; 2],
    }

    impl Things<'_> {
        fn next(&mut self, row: &str, db: &Db) -> io::Result<Plan> {
            let in_segments = match row {
                "step" => return self.elmdb.plan(&self.trace.step()),
                "app" => true,
                "appended" => false,
                other => return Err(io::Error::other(format!("`{other}` is not a row"))),
            };
            let left = &mut self.flushes[usize::from(in_segments)];
            if let Some(flush) = left.pop_front() {
                return Ok(flush);
            }
            let commits = if in_segments {
                self.trace.streamed_reply_as_the_app_writes_it()
            } else {
                self.trace.streamed_reply()
            };
            let mut plans =
                commits.iter().map(|commit| self.elmdb.plan(commit)).collect::<io::Result<VecDeque<_>>>()?;
            let message = plans.pop_front().ok_or_else(|| io::Error::other("a reply of no commits"))?;
            door::run(db, &message)?;
            let first = plans.pop_front().ok_or_else(|| io::Error::other("a reply of no flushes"))?;
            self.flushes[usize::from(in_segments)] = plans;
            Ok(first)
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

    pub fn side(dir: &Path, small: bool) -> Result<(), String> {
        let _ = fs::remove_dir_all(dir);
        let (lmdb_dir, door_dir) = (dir.join("lmdb"), dir.join("door"));
        fs::create_dir_all(&lmdb_dir).map_err(failed)?;
        fs::create_dir_all(&door_dir).map_err(failed)?;
        let shape = if small { Shape::SMALL } else { Shape::APACK };
        let env = Env::open(&lmdb_dir).map_err(failed)?;
        let db = Db::open_with(&door_dir, hardwood::Options::default().page_size(16_384)).map_err(failed)?;
        let mut things = Things {
            trace: Trace::new(shape),
            elmdb: ElmdbV2::open(&env, shape.text_indexed).map_err(failed)?,
            flushes: [VecDeque::new(), VecDeque::new()],
        };
        for commit in things.trace.load() {
            let plan = things.elmdb.plan_of_a_load(&commit).map_err(failed)?;
            door::run(&db, &plan).map_err(failed)?;
        }
        let rest = || -> Result<(), String> {
            db.wait_durable(db.committed()).map_err(failed)?;
            synced_whole(&door_dir).map_err(failed)
        };
        rest()?;

        let (hears, mut says) = (io::stdin().lock(), io::stdout().lock());
        writeln!(says, "loaded").and_then(|()| says.flush()).map_err(failed)?;
        for line in hears.lines() {
            let row = line.map_err(failed)?;
            if row == REST {
                // At rest: nothing it has written is left for the system to write back in another's time.
                rest()?;
                writeln!(says, "rested").and_then(|()| says.flush()).map_err(failed)?;
                continue;
            }
            let plan = things.next(&row, &db).map_err(failed)?;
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
    #[derive(Clone, Copy)]
    struct Did {
        nanos: u64,
        asked: (u64, u64),
        /// Whether its journal is shorter than it was after the thing before.
        checkpointed: bool,
    }

    impl Side {
        /// Start it. It is loading when this returns, and [`Side::loaded`] waits for it.
        fn start(program: &str, dir: &Path, small: bool) -> io::Result<Side> {
            let mut process = Command::new(program)
                .arg(SIDE)
                .arg(dir)
                .args(small.then_some(SMALL))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?;
            let says = BufReader::new(process.stdout.take().expect("its output is piped"));
            let hears = process.stdin.take();
            Ok(Side { process, hears, says, journal: 0 })
        }

        fn said(&mut self) -> io::Result<String> {
            let mut said = String::new();
            self.says.read_line(&mut said)?;
            Ok(said.trim().to_string())
        }

        fn told(&mut self, word: &str) -> io::Result<String> {
            let hears = self.hears.as_mut().expect("it is not ended");
            writeln!(hears, "{word}").and_then(|()| hears.flush())?;
            self.said()
        }

        fn loaded(&mut self) -> io::Result<()> {
            match self.said()?.as_str() {
                "loaded" => Ok(()),
                said => Err(io::Error::other(format!("a side said `{said}` where it would say it is loaded"))),
            }
        }

        fn rests(&mut self) -> io::Result<()> {
            match self.told(REST)?.as_str() {
                "rested" => Ok(()),
                said => Err(io::Error::other(format!("a side said `{said}` where it would say it is at rest"))),
            }
        }

        fn does(&mut self, row: &str) -> io::Result<Did> {
            let said = self.told(row)?;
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

    /// The ring the four sides are: the two of `a`, sides 0 and 1, then the two of `b` the other way, 3 and 2. Each
    /// is next to the other of its build and to one of the other build.
    const RING: [usize; 4] = [0, 1, 3, 2];

    /// The order the four sides do thing `at` in: along the ring from one of the four, one way round for four things
    /// and the other way for the next four. So over eight things each side is in each place twice, and each two
    /// next to each other in the ring run one straight after the other six times, three with either first.
    pub fn order(at: usize) -> [usize; 4] {
        let (from, back) = (at % 4, (at / 4) % 2 == 1);
        [0, 1, 2, 3].map(|step| RING[if back { (from + 4 - step) % 4 } else { (from + step) % 4 }])
    }

    /// What two sides that ran one straight after the other are a pair of, the lesser first: the floor of `a`'s two,
    /// the floor of `b`'s two, or one of `a`'s against one of `b`'s, which is read.
    pub fn pair_of(first: usize, second: usize) -> &'static str {
        match (first.min(second), first.max(second)) {
            (0, 1) => "floor-a",
            (2, 3) => "floor-b",
            _ => "read",
        }
    }

    pub fn drive(args: &[&str]) -> Result<(), String> {
        let (args, small) = match args {
            [args @ .., small] if *small == SMALL => (args, true),
            args => (args, false),
        };
        let [a, b, rows, count] = args else {
            return Err("hardwood-measure paired <a> <b> <rows> <pairs> [small]".to_string());
        };
        let rows: Vec<&str> = rows.split(',').collect();
        if let Some(other) = rows.iter().find(|row| !ROWS.contains(row)) {
            return Err(format!("`{other}` is not a row: step, app or appended"));
        }
        let count: usize = count.parse().map_err(|_| format!("`{count}` is not a number of pairs"))?;
        let under = std::env::temp_dir().join(format!("hardwood-paired-{}", std::process::id()));
        // A trial's round is a twentieth: it is of the taking of turns, and no time it prints is read.
        let round = if small { ROUND / 20 } else { ROUND };

        // All four started before any is waited for, so that they load at once and none lies still while another
        // loads.
        let mut sides = Vec::new();
        let mut ran = || -> io::Result<()> {
            for (name, program) in [("a1", a), ("a2", a), ("b1", b), ("b2", b)] {
                sides.push(Side::start(program, &under.join(name), small)?);
            }
            for side in &mut sides {
                side.loaded()?;
            }
            if small {
                println!("READ the trace's file at a hundredth of its size: a trial of the measure, and no reading");
            }
            for row in &rows {
                for side in &mut sides {
                    side.rests()?;
                }
                let (mut of_a, mut of_b, mut read) = (Vec::new(), Vec::new(), Vec::new());
                for at in 0..round + count {
                    let order = order(at);
                    let mut did = [None; 4];
                    for which in order {
                        did[which] = Some(sides[which].does(row)?);
                    }
                    let did = did.map(|did: Option<Did>| did.expect("each of the four did it"));
                    if let Some(other) = did.iter().find(|other| other.asked != did[0].asked) {
                        return Err(io::Error::other(format!(
                            "{row}, thing {at}: one side was asked {:?} and another {:?}",
                            did[0].asked, other.asked
                        )));
                    }
                    if at < round {
                        continue;
                    }
                    // The three pairs of sides that ran one straight after the other: in each, the side of the
                    // lesser number is its `a`.
                    for (place, next) in order.windows(2).enumerate() {
                        let (left, right) = (next[0].min(next[1]), next[0].max(next[1]));
                        let (which, a_first) = (pair_of(left, right), next[0] == left);
                        println!(
                            "PAIR {row} {which} {} {} {} {} {} {}{} {place}",
                            at - round,
                            did[left].nanos,
                            did[right].nanos,
                            if a_first { "a" } else { "b" },
                            did[left].asked.0,
                            if did[left].checkpointed { "A" } else { "-" },
                            if did[right].checkpointed { "B" } else { "-" },
                        );
                        let pair = (Pair { a: did[left].nanos, b: did[right].nanos, a_first }, did[left].asked.0);
                        match which {
                            "floor-a" => of_a.push(pair),
                            "floor-b" => of_b.push(pair),
                            _ => read.push(pair),
                        }
                    }
                }
                judged(row, [&of_a, &of_b], &read).map_err(io::Error::other)?;
            }
            Ok(())
        };
        let ran = ran();
        for side in sides {
            side.end();
        }
        let _ = fs::remove_dir_all(&under);
        ran.map_err(failed)
    }

    #[cfg(test)]
    mod tests {
        use super::{order, pair_of};

        #[test]
        fn each_side_is_in_each_place_as_often_and_each_pair_is_kept_as_often_with_either_first() {
            let mut places = [[0_usize; 4]; 4];
            let mut kept = std::collections::BTreeMap::new();
            for at in 0..800 {
                let order = order(at);
                let mut sorted = order;
                sorted.sort_unstable();
                assert_eq!(sorted, [0, 1, 2, 3], "{at}: every side does every thing once");
                for (place, side) in order.iter().enumerate() {
                    places[*side][place] += 1;
                }
                for next in order.windows(2) {
                    let (left, right) = (next[0].min(next[1]), next[0].max(next[1]));
                    // Two of one build that are not each other's floor are never next to each other.
                    assert!([(0, 1), (2, 3), (0, 2), (1, 3)].contains(&(left, right)), "{at}: {order:?}");
                    *kept.entry((left, right, next[0] == left)).or_insert(0_usize) += 1;
                }
            }
            assert_eq!(places, [[200; 4]; 4]);
            // Each of the ring's four pairs, with either side first, 300 times of 800 things.
            assert_eq!(kept.len(), 8);
            assert!(kept.values().all(|times| *times == 300), "{kept:?}");
            assert_eq!(
                [pair_of(0, 1), pair_of(2, 3), pair_of(0, 2), pair_of(1, 3)],
                ["floor-a", "floor-b", "read", "read"]
            );
        }
    }
}
