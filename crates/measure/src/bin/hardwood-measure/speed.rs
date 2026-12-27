//! The speed claims of stage 5's gate: the door read beside LMDB as elmdb used it, in one program under one load,
//! for what each of stage 0's baselines read of LMDB alone.
//!
//! Each reading takes both, the two taking turns round by round, and says of each figure whether the door's holds
//! the claim. A record is a claim held (`xtask/src/ledger.rs` counts the file), so a reading in which the door's
//! does not hold is printed and refused as a failure, and no record is written of it.

#[cfg(not(unix))]
mod not_here {
    use hardwood_measure::conditions::Conditions;
    use hardwood_measure::record::Record;
    use std::path::Path;

    fn no() -> Result<Record, String> {
        Err(format!("{}LMDB is read beside the door on macOS and Linux", crate::NOT_HERE))
    }
    pub fn reads(_: &Path, _: &str, _: &Conditions) -> Result<Record, String> {
        no()
    }
    pub fn durable_commit(_: &Path, _: &str, _: &Conditions) -> Result<Record, String> {
        no()
    }
    pub fn step_and_reply_durable(_: &Path, _: &str, _: &Conditions) -> Result<Record, String> {
        no()
    }
    pub fn step_and_reply_unsynced(_: &Path, _: &str, _: &Conditions) -> Result<Record, String> {
        no()
    }
}
#[cfg(not(unix))]
pub use not_here::{durable_commit, reads, step_and_reply_durable, step_and_reply_unsynced};

#[cfg(unix)]
pub use unix::{durable_commit, reads, step_and_reply_durable, step_and_reply_unsynced};

#[cfg(unix)]
mod unix {
    use std::ops::Bound;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};
    use std::{fs, io};

    use hardwood::{Db, Durability};
    use hardwood_measure::conditions::{Conditions, volume};
    use hardwood_measure::door::{self, refused};
    use hardwood_measure::elmdb_on_lmdb::{ELMDB, ElmdbOnLmdb, Plan};
    use hardwood_measure::lmdb::{Database, Env};
    use hardwood_measure::passes::{self, Pair, Store};
    use hardwood_measure::record::Record;
    use hardwood_measure::timing::{Timing, say};
    use hardwood_measure::trace::{Rng, Shape, Trace};

    use crate::durable_commit::{self, PROCESSES, Seal, Taken};

    fn failed(error: io::Error) -> String {
        format!("the reading failed: {error}")
    }

    fn door_failed(error: hardwood::Error) -> String {
        failed(refused(&error))
    }

    /// What went wrong inside a read or a write of the door: what it refused, or what was found.
    enum Wrong {
        Refused(hardwood::Error),
        Found(String),
    }

    impl From<hardwood::Error> for Wrong {
        fn from(error: hardwood::Error) -> Wrong {
            Wrong::Refused(error)
        }
    }

    fn wrong(wrong: Wrong) -> String {
        match wrong {
            Wrong::Refused(error) => door_failed(error),
            Wrong::Found(found) => format!("the reading failed: {found}"),
        }
    }

    /// A directory of its own for each of the two under the build's, emptied first.
    fn places(repository: &Path, reading: &str) -> io::Result<(PathBuf, PathBuf)> {
        let dir = repository.join("target").join("measure").join(reading);
        let _ = fs::remove_dir_all(&dir);
        let (lmdb, door) = (dir.join("lmdb"), dir.join("door"));
        fs::create_dir_all(&lmdb)?;
        fs::create_dir_all(&door)?;
        Ok((lmdb, door))
    }

    /// How a figure stands to the claim a record is of.
    #[derive(Clone, Copy, PartialEq)]
    enum Stands {
        /// It is the claim's, and the door's holds it.
        Holds,
        /// It is the claim's, and the door's does not hold it: no record is written.
        Fails,
        /// It is not the claim's: read by the same run and set beside it, and neither held nor failed.
        Apart,
    }

    impl Stands {
        /// Of a figure that is the claim's.
        fn of(holds: bool) -> Stands {
            if holds { Stands::Holds } else { Stands::Fails }
        }

        /// What a row of the record ends with.
        fn said(self) -> &'static str {
            match self {
                Stands::Holds => "It holds.",
                Stands::Fails => "It does not hold.",
                Stands::Apart => "Not held to this claim.",
            }
        }
    }

    /// One figure read of both: LMDB's and the door's, and how the door's stands to the claim.
    struct Beside {
        what: String,
        lmdb: Timing,
        door: Timing,
        stands: Stands,
    }

    impl Beside {
        /// The door's holds if its median is no more than LMDB's.
        fn no_slower(what: &str, lmdb: Timing, door: Timing) -> Beside {
            let stands = Stands::of(door.median() <= lmdb.median());
            Beside { what: what.to_string(), lmdb, door, stands }
        }

        /// The door's holds if its median is less than LMDB's.
        fn faster(what: &str, lmdb: Timing, door: Timing) -> Beside {
            let stands = Stands::of(door.median() < lmdb.median());
            Beside { what: what.to_string(), lmdb, door, stands }
        }

        /// The door's holds if its median is no more than `over` parts in `under` of LMDB's.
        fn within((over, under): (u32, u32), what: &str, lmdb: Timing, door: Timing) -> Beside {
            let stands = Stands::of(door.median() * under <= lmdb.median() * over);
            Beside { what: what.to_string(), lmdb, door, stands }
        }

        /// A figure the record's claim is not of: read by the same run and set beside it.
        fn apart(what: &str, lmdb: Timing, door: Timing) -> Beside {
            Beside { what: what.to_string(), lmdb, door, stands: Stands::Apart }
        }

        /// The two medians and the door's as a share of LMDB's, in a phrase.
        fn said(&self) -> String {
            format!(
                "{} {} on the door against {} on LMDB ({:.2} of LMDB's)",
                self.what,
                say(self.door.median()),
                say(self.lmdb.median()),
                self.door.median().as_secs_f64() / self.lmdb.median().as_secs_f64()
            )
        }

        /// A row of the record: both, each with its spread, and how the door's stands to the claim.
        fn row(&self) -> String {
            format!("The door: {}. LMDB: {}. {}", self.door.phrase(), self.lmdb.phrase(), self.stands.said())
        }
    }

    /// One figure as a record holds it: what it is, its row, and how the door's stands to the claim.
    struct Held {
        what: String,
        row: String,
        stands: Stands,
    }

    impl From<&Beside> for Held {
        fn from(figure: &Beside) -> Held {
            Held { what: figure.what.clone(), row: figure.row(), stands: figure.stands }
        }
    }

    /// The record, if every figure of its claim holds; if one does not, the record printed and refused, and nothing
    /// written. A figure apart from the claim is in the record and decides nothing.
    fn held(record: Record, figures: &[Beside]) -> Result<Record, String> {
        held_all(record, &figures.iter().map(Held::from).collect::<Vec<_>>())
    }

    /// As [`held`], of figures of any kind.
    fn held_all(record: Record, figures: &[Held]) -> Result<Record, String> {
        let record = figures.iter().fold(record, |record, figure| record.with("", &figure.what, &figure.row));
        let short: Vec<&str> =
            figures.iter().filter(|figure| figure.stands == Stands::Fails).map(|figure| figure.what.as_str()).collect();
        if short.is_empty() {
            Ok(record)
        } else {
            Err(format!(
                "the claim does not hold, so no record is written. Not held: {}.\n\n{}",
                short.join("; "),
                record.markdown()
            ))
        }
    }

    /// What every one of these records says of the two programs, after what it says of itself.
    fn about(record: Record, page: Option<usize>, repository: &Path) -> Record {
        let page =
            page.map_or_else(String::new, |page| format!("; pages of {page} bytes, which it takes from the system"));
        record
            .with(
                "Program",
                "The door",
                "`hardwood`, in `crates/hardwood`, opened with no options: every sync it makes is made",
            )
            .with(
                "The door",
                "LMDB",
                &format!("`lmdb-master-sys` 0.2.6, opened `MDB_NOTLS`, `MDB_NOSYNC`, `MDB_NORDAHEAD`{page}"),
            )
            .with("System", "Volume", &volume(&repository.join("target")))
    }

    // Reads.

    const READ_KEYS: u64 = 1_000_000;
    const READ_ROUNDS: usize = 200;
    const BATCH: u64 = 1_000;
    const RANGE: u64 = 100_000;
    const READ_VALUE: usize = 100;

    /// A 48-byte key: 36 bytes every key shares, then the row, as `baseline.point-read` has it.
    fn row_key(row: u64) -> [u8; 48] {
        let mut key = *b"elmdb/baseline/Type/point-read/field\0\0\0\0\0\0\0\0\0\0\0\0";
        key[36..44].copy_from_slice(&row.to_be_bytes());
        key
    }

    /// A 32-byte key of an index: 24 bytes every key shares, then the entry, as `baseline.range-count` has it.
    fn index_key(entry: u64) -> [u8; 32] {
        let mut key = *b"elmdb/baseline/index/val\0\0\0\0\0\0\0\0";
        key[24..].copy_from_slice(&entry.to_be_bytes());
        key
    }

    /// `READ_KEYS` rows into LMDB's `database` and the door's `tree`, keys from `key` and every value `value`: on
    /// LMDB in commits of ten thousand, on the door loaded aside and planted, each the quickest way it has.
    fn fill<const N: usize>(
        env: &Env,
        database: Database,
        db: &Db,
        tree: &[u8],
        key: impl Fn(u64) -> [u8; N],
        value: &[u8],
    ) -> Result<(), String> {
        const AT_ONCE: u64 = 10_000;
        for batch in 0..READ_KEYS / AT_ONCE {
            let keys: Vec<[u8; N]> = (0..AT_ONCE).map(|at| key(batch * AT_ONCE + at)).collect();
            let puts: Vec<(&[u8], &[u8])> = keys.iter().map(|key| (key.as_slice(), value)).collect();
            env.commit_into(database, &puts).map_err(failed)?;
        }
        env.sync().map_err(failed)?;
        let mut loading = db.load();
        for at in 0..READ_KEYS {
            loading.put(&key(at), value).map_err(door_failed)?;
        }
        let loaded = loading.seal().map_err(door_failed)?;
        db.write(|tx| tx.plant(tree, &loaded)).map_err(door_failed)?;
        Ok(())
    }

    fn the_rows(db: &Db, [keys, apart]: [&[u64]; 2], into: &mut [Duration; 2]) -> Result<(), String> {
        let read = |snap: &mut hardwood::Snap<'_>, row: u64| -> Result<(), Wrong> {
            // As LMDB's read: the bytes summed where they lie, given by a closure (E3).
            let summed = |value: &[u8]| (value.len(), value.iter().map(|byte| u64::from(*byte)).sum::<u64>());
            match snap.get_with(b"rows", &row_key(row), summed)? {
                Some((READ_VALUE, sum)) => {
                    std::hint::black_box(sum);
                    Ok(())
                }
                other => Err(Wrong::Found(format!("row {row} read as {other:?}"))),
            }
        };
        let began = Instant::now();
        db.read(|snap| keys.iter().try_for_each(|row| read(snap, *row))).map_err(wrong)?;
        into[0] = began.elapsed() / keys.len() as u32;
        let began = Instant::now();
        for row in apart {
            db.read(|snap| read(snap, *row)).map_err(wrong)?;
        }
        into[1] = began.elapsed() / apart.len() as u32;
        Ok(())
    }

    fn lmdb_rows(env: &Env, [keys, apart]: [&[u64]; 2], into: &mut [Duration; 2]) -> Result<(), String> {
        let rows = env.rows();
        let read = |reading: &hardwood_measure::lmdb::Reading<'_>, row: u64| -> io::Result<()> {
            match reading.get(rows, &row_key(row))? {
                Some((READ_VALUE, _)) => Ok(()),
                other => Err(io::Error::other(format!("row {row} read as {other:?}"))),
            }
        };
        let began = Instant::now();
        {
            let reading = env.read().map_err(failed)?;
            keys.iter().try_for_each(|row| read(&reading, *row)).map_err(failed)?;
        }
        into[0] = began.elapsed() / keys.len() as u32;
        let began = Instant::now();
        for row in apart {
            let reading = env.read().map_err(failed)?;
            read(&reading, *row).map_err(failed)?;
        }
        into[1] = began.elapsed() / apart.len() as u32;
        Ok(())
    }

    pub fn reads(repository: &Path, command: &str, conditions: &Conditions) -> Result<Record, String> {
        let (lmdb_dir, door_dir) = places(repository, "speed-reads").map_err(failed)?;
        let env = Env::open(&lmdb_dir).map_err(failed)?;
        let db = Db::open(&door_dir).map_err(door_failed)?;
        let index = env.database(c"index").map_err(failed)?;
        fill(&env, env.rows(), &db, b"rows", row_key, &[0xa5; READ_VALUE])?;
        fill(&env, index, &db, b"index", index_key, &[0; 8])?;

        // Every row and every entry is read once on both before anything is timed, so both files are in memory.
        let every: Vec<u64> = (0..READ_KEYS).collect();
        let mut unused = [Duration::ZERO; 2];
        lmdb_rows(&env, [&every, &every], &mut unused)?;
        the_rows(&db, [&every, &every], &mut unused)?;
        let whole = (Bound::Included(index_key(0).to_vec()), Bound::Excluded(index_key(READ_KEYS).to_vec()));
        let (scanned, _) = db.read(|snap| snap.scan(b"index", &whole, false, usize::MAX)).map_err(door_failed)?;
        let walked = env.read().and_then(|reading| reading.count(index, &index_key(0), &index_key(READ_KEYS)));
        if scanned.len() as u64 != READ_KEYS || walked.map_err(failed)? != READ_KEYS {
            return Err("an index does not hold what was put in it".to_string());
        }

        let mut random = Rng::new(1);
        let (mut lmdb, mut door) =
            ([Vec::new(), Vec::new(), Vec::new(), Vec::new()], [Vec::new(), Vec::new(), Vec::new(), Vec::new()]);
        for round in 0..READ_ROUNDS {
            // The reads with a snapshot around each are of keys of their own, so that neither kind reads what the
            // other has just brought into the cache.
            let keys: Vec<u64> = (0..BATCH).map(|_| random.below(READ_KEYS)).collect();
            let apart: Vec<u64> = (0..BATCH).map(|_| random.below(READ_KEYS)).collect();
            let from = random.below(READ_KEYS - RANGE);
            let range = (Bound::Included(index_key(from).to_vec()), Bound::Excluded(index_key(from + RANGE).to_vec()));
            let (mut on_lmdb, mut on_door) = ([Duration::ZERO; 4], [Duration::ZERO; 4]);
            let mut lmdb_round = || -> Result<(), String> {
                let mut points = [Duration::ZERO; 2];
                lmdb_rows(&env, [&keys, &apart], &mut points)?;
                on_lmdb[..2].copy_from_slice(&points);
                let reading = env.read().map_err(failed)?;
                let began = Instant::now();
                let counted = reading.count(index, &index_key(from), &index_key(from + RANGE)).map_err(failed)?;
                on_lmdb[2] = began.elapsed();
                let began = Instant::now();
                let rows = reading
                    .scan(
                        index,
                        (
                            Bound::Included(index_key(from).as_slice()),
                            Bound::Excluded(index_key(from + RANGE).as_slice()),
                        ),
                        false,
                        usize::MAX,
                    )
                    .map_err(failed)?;
                on_lmdb[3] = began.elapsed();
                if counted != RANGE || rows.len() as u64 != RANGE {
                    return Err(format!("LMDB counted a range of {RANGE} as {counted} and scanned {}", rows.len()));
                }
                Ok(())
            };
            let mut door_round = || -> Result<(), String> {
                let mut points = [Duration::ZERO; 2];
                the_rows(&db, [&keys, &apart], &mut points)?;
                on_door[..2].copy_from_slice(&points);
                let ((counted, rows), _) = db
                    .read(|snap| {
                        let began = Instant::now();
                        let counted = snap.count_in(b"index", &range)?;
                        on_door[2] = began.elapsed();
                        let began = Instant::now();
                        let rows = snap.scan(b"index", &range, false, usize::MAX)?;
                        on_door[3] = began.elapsed();
                        Ok::<_, hardwood::Error>((counted, rows.len() as u64))
                    })
                    .map_err(door_failed)?;
                if counted != RANGE || rows != RANGE {
                    return Err(format!("the door counted a range of {RANGE} as {counted} and scanned {rows}"));
                }
                Ok(())
            };
            if round.is_multiple_of(2) {
                lmdb_round()?;
                door_round()?;
            } else {
                door_round()?;
                lmdb_round()?;
            }
            for at in 0..4 {
                lmdb[at].push(on_lmdb[at]);
                door[at].push(on_door[at]);
            }
        }
        let [lmdb_in, lmdb_around, lmdb_count, lmdb_scan] = lmdb.map(Timing::of);
        let [door_in, door_around, door_count, door_scan] = door.map(Timing::of);
        let figures = [
            Beside::no_slower("A point read inside one snapshot", lmdb_in, door_in),
            Beside::no_slower("A point read with a snapshot begun and ended around it", lmdb_around, door_around),
            Beside::no_slower(&format!("A count over {RANGE} keys"), lmdb_count, door_count),
            Beside::no_slower(&format!("A scan of {RANGE} rows"), lmdb_scan, door_scan),
        ];
        let page = env.page_size();
        drop(env);
        drop(db);
        let _ = fs::remove_dir_all(lmdb_dir.parent().expect("it is in a directory of its own"));

        let reading = figures.iter().map(Beside::said).collect::<Vec<_>>().join("; ");
        let record = Record::new(
            "speed.reads-no-slower",
            "A point read and a range scan through the door are no slower than LMDB's baselines.",
            &format!("{reading}."),
            &format!(
                "On each, what `baseline.point-read` and `baseline.range-count` read of LMDB, the two taking turns \
                 round by round. A point read is of a row chosen at random among {READ_KEYS}, each a {READ_VALUE}-byte \
                 value under a 48-byte key whose first 36 bytes every key shares: {BATCH} of them make a round, read \
                 inside one snapshot, and {BATCH} others each with a snapshot of its own, and a round's time is \
                 divided by {BATCH}. LMDB's read sums the bytes it finds where they lie, and so does the door's, which a \
                 closure is given them for. A count and a scan are of a range of {RANGE} keys of an index of \
                 {READ_KEYS} entries, each an 8-byte value under a 32-byte key whose first 24 bytes every key \
                 shares, from a start chosen at random each round: LMDB's count steps a cursor over every key, as \
                 elmdb counts, and the door's is its own; each scan copies every row out. {READ_ROUNDS} rounds are \
                 kept. LMDB is filled in commits of ten thousand and the door by a load planted in one write, and \
                 every row of both is read once before anything is timed, so both files are in memory"
            ),
            command,
            conditions,
            "This is the door's read path against LMDB's on the same keys, the same rounds and the same load. Each \
             figure is held to the claim by its median, the door's no more than LMDB's; the spread is in its row. \
             Both files are in memory, so it is a reading of search and copying, not of the disk.",
        );
        held(about(record, Some(page), repository), &figures)
    }

    // Durable commits.

    pub fn durable_commit(repository: &Path, command: &str, conditions: &Conditions) -> Result<Record, String> {
        let dir = repository.join("target").join("measure").join("speed-durable-commit");
        let _ = fs::remove_dir_all(&dir);
        let on_lmdb = durable_commit::taken(&dir.join("lmdb"), Store::Lmdb).map_err(failed)?;
        let on_door = durable_commit::taken(&dir.join("door"), Store::Door).map_err(failed)?;
        let _ = fs::remove_dir_all(&dir);
        let Taken { alone: lmdb_alone, together: lmdb_together, rate: lmdb_rate, page_size } = on_lmdb;
        let Taken { alone: door_alone, together: door_together, rate: door_rate, .. } = on_door;
        let figures = [
            Beside::faster("A small durable commit alone", lmdb_alone, door_alone),
            Beside::faster(
                &format!("A small durable commit from {PROCESSES} processes at once"),
                lmdb_together,
                door_together,
            ),
        ];
        let reading = figures.iter().map(Beside::said).collect::<Vec<_>>().join("; ");
        let record = Record::new(
            "speed.durable-commit-faster",
            "A small durable commit, alone and from four processes, is faster than LMDB's baseline.",
            &format!(
                "{reading}; from {PROCESSES} at once, {door_rate:.0} commits a second between them on the door and \
                 {lmdb_rate:.0} on LMDB."
            ),
            &format!(
                "On each, what `baseline.durable-commit` reads of LMDB: one commit, from beginning its write to the \
                 return of what makes it durable, putting one row, a {}-byte value under a 20-byte key, into a tree \
                 of {} such rows; then the same from {PROCESSES} processes at once. LMDB's is made durable as \
                 elmdb's durability gate makes a strict commit: under a file lock, `mdb_env_sync` with force, a slot \
                 written to a file beside the data, and that file synced. The door's is `Db::write` and then \
                 `Db::wait_durable` of its commit, answered durable. LMDB's run comes first and the door's after, \
                 each in a directory of its own; the first {} rounds of each run are not kept, and {} are",
                durable_commit::VALUE,
                durable_commit::KEYS,
                durable_commit::SETTLING,
                durable_commit::ROUNDS
            ),
            command,
            conditions,
            "This is a commit made durable on each, against the same clock: on LMDB two syncs, the data file and the \
             slot, and on the door what its journal needs. Each figure is held to the claim by its median, the \
             door's less than LMDB's; the spread is in its row. The rates count every commit of all the processes, \
             the ones not kept included, over the time from telling them to go until the last had finished.",
        );
        held(about(record, page_size, repository), &figures)
    }

    // The step and the streamed reply.

    /// How many steps of a row are kept, half of them in each half of it.
    const STEP_ROUNDS: usize = 200;
    /// How many steps at the head of each pass are run and not kept.
    const STEP_SETTLING: usize = 20;
    /// How many replies of a row are kept, half of them in each half of it.
    const REPLIES: usize = 6;
    /// How many replies at the head of each pass are run and not kept.
    const REPLY_SETTLING: usize = 1;
    /// How many passes each store makes of a row (`passes::alone`).
    const PASSES: usize = 2;

    /// elmdb's lowering on LMDB, LMDB under it, the door beside it, and what makes each durable: each plan made once and
    /// run on both.
    struct Both<'env> {
        env: &'env Env,
        elmdb: ElmdbOnLmdb<'env>,
        seal: Seal,
        db: Db,
        door_dir: PathBuf,
    }

    /// A reply: the commit that makes its message, which is not timed, and each of its flushes.
    struct Reply {
        message: Plan,
        flushes: Vec<Plan>,
    }

    /// Both, asked for a row with nothing synced or with every commit made durable.
    struct Asked<'both, 'env> {
        both: &'both mut Both<'env>,
        sealed: bool,
    }

    impl Pair<Plan> for Asked<'_, '_> {
        type Error = io::Error;

        fn run(&mut self, on: Store, plan: &Plan) -> io::Result<Duration> {
            self.both.timed(on, plan, self.sealed)
        }

        fn rest(&mut self) -> io::Result<()> {
            self.both.rest()
        }
    }

    impl Pair<Reply> for Asked<'_, '_> {
        type Error = io::Error;

        fn run(&mut self, on: Store, reply: &Reply) -> io::Result<Duration> {
            match on {
                Store::Lmdb => self.both.elmdb.run(&reply.message)?,
                Store::Door => drop(door::run(&self.both.db, &reply.message)?),
            }
            let mut took = Duration::ZERO;
            for flush in &reply.flushes {
                took += self.both.timed(on, flush, self.sealed)?;
            }
            Ok(took)
        }

        fn rest(&mut self) -> io::Result<()> {
            self.both.rest()
        }
    }

    /// Sync every file under `dir`.
    fn synced_whole(dir: &Path) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                synced_whole(&path)?;
            } else {
                fs::File::open(&path)?.sync_all()?;
            }
        }
        Ok(())
    }

    impl Both<'_> {
        fn lmdb(&mut self, plan: &Plan, sealed: bool) -> io::Result<Duration> {
            let began = Instant::now();
            self.elmdb.run(plan)?;
            if sealed {
                self.seal.seal(self.env)?;
            }
            Ok(began.elapsed())
        }

        fn door(&mut self, plan: &Plan, sealed: bool) -> io::Result<Duration> {
            let began = Instant::now();
            let commit = door::run(&self.db, plan)?;
            if sealed {
                match self.db.wait_durable(commit.seq).map_err(|error| refused(&error))? {
                    Durability::Durable => {}
                    other => return Err(io::Error::other(format!("a commit of the door was answered {other:?}"))),
                }
            }
            Ok(began.elapsed())
        }

        /// Run `plan` on one of the two and say how long it took.
        fn timed(&mut self, on: Store, plan: &Plan, sealed: bool) -> io::Result<Duration> {
            match on {
                Store::Lmdb => self.lmdb(plan, sealed),
                Store::Door => self.door(plan, sealed),
            }
        }

        /// Bring both to rest, off the clock: LMDB sealed as a strict commit is, the door's commits made durable,
        /// and every file of the door's synced, the pages its commits wrote and no checkpoint has synced among
        /// them. What either leaves for the system to write back is otherwise written in the other's time.
        fn rest(&mut self) -> io::Result<()> {
            self.seal.seal(self.env)?;
            self.db.wait_durable(self.db.committed()).map_err(|error| refused(&error))?;
            synced_whole(&self.door_dir)
        }
    }

    /// How much more of its data file the door may have than LMDB has of its own, as a share of LMDB's: a quarter.
    const SIZE_SHARE: u64 = 4;
    /// How much the steps may grow the door's data file past what they grow LMDB's, beyond that share: 16 MiB.
    const SIZE_SLACK: u64 = 16 << 20;

    /// How long each data file is: LMDB's `data.mdb` and the door's `data`, what each has given out of the file.
    #[derive(Clone, Copy)]
    struct Sizes {
        lmdb: u64,
        door: u64,
    }

    impl Sizes {
        fn of(lmdb: &Path, door: &Path) -> io::Result<Sizes> {
            Ok(Sizes { lmdb: fs::metadata(lmdb.join("data.mdb"))?.len(), door: fs::metadata(door.join("data"))?.len() })
        }

        /// The door's no longer than LMDB's and a quarter of it.
        fn held(self, what: &str) -> Held {
            let holds = self.door <= self.lmdb + self.lmdb / SIZE_SHARE;
            Held { what: what.to_string(), row: self.row(holds), stands: Stands::of(holds) }
        }

        /// What the steps grew the door's by, from `before`, no more than they grew LMDB's, a quarter of LMDB's
        /// besides, and 16 MiB: a file whose free space is said again and again takes its own pages, and no more.
        fn grown(self, before: Sizes, what: &str) -> Held {
            let (lmdb, door) = (self.lmdb.saturating_sub(before.lmdb), self.door.saturating_sub(before.door));
            let holds = door <= lmdb + self.lmdb / SIZE_SHARE + SIZE_SLACK;
            Held { what: what.to_string(), row: Sizes { lmdb, door }.row(holds), stands: Stands::of(holds) }
        }

        fn row(self, holds: bool) -> String {
            format!("The door: {} bytes. LMDB: {} bytes. {}", self.door, self.lmdb, Stands::of(holds).said())
        }
    }

    /// The `n`th flush of a reply as the exemplar writes one: 40 to 120 bytes, about 80.
    fn flush(n: u64) -> Vec<u8> {
        let len = 40 + (n * 37 % 81);
        (0..len).map(|at| b"abcdefghijklmnopqrstuvwxyz ,."[((n * 13 + at) % 29) as usize]).collect()
    }

    /// What of LMDB's time the step and the reply may take with nothing synced (`speed.step-and-reply-unsynced`):
    /// five parts in two, two and a half times. It is the measurer's figure (2026-12-14), and it leaves each row the
    /// most it has read and as much again, of itself, as it has been seen to move by from one run to another with
    /// nothing changed: by the four runs of this program at `4658e11` that took a reading, each on a runner
    /// (2026-12-15, #465), a step 1.77 of LMDB's and 30 parts in 100, 2.29; a reply as the app writes one 1.98 and 14,
    /// 2.25; a reply appended to 1.79 and 11, 1.99. The most of any row with the widest movement of any other is 2.56,
    /// and is not left room for: no row has read so.
    const UNSYNCED_WITHIN: (u32, u32) = (5, 2);

    /// Which of the two claims of the step and the reply a reading is held to. Both are read by the one run, and a
    /// record holds the rows of the other beside its own.
    #[derive(Clone, Copy, PartialEq)]
    enum Of {
        Durable,
        Unsynced,
    }

    /// The step and the reply, each made durable, beside LMDB: the record of `speed.step-and-reply-durable`.
    pub fn step_and_reply_durable(repository: &Path, command: &str, conditions: &Conditions) -> Result<Record, String> {
        step_and_reply(Of::Durable, repository, command, conditions)
    }

    /// The step and the reply with nothing synced, beside LMDB: the record of `speed.step-and-reply-unsynced`.
    pub fn step_and_reply_unsynced(
        repository: &Path,
        command: &str,
        conditions: &Conditions,
    ) -> Result<Record, String> {
        step_and_reply(Of::Unsynced, repository, command, conditions)
    }

    fn step_and_reply(of: Of, repository: &Path, command: &str, conditions: &Conditions) -> Result<Record, String> {
        let (lmdb_dir, door_dir) = places(repository, "speed-step-and-reply").map_err(failed)?;
        let shape = Shape::APACK;
        let env = Env::open(&lmdb_dir).map_err(failed)?;
        let mut both = Both {
            env: &env,
            elmdb: ElmdbOnLmdb::open(&env, shape.text_indexed).map_err(failed)?,
            seal: Seal::open(&lmdb_dir).map_err(failed)?,
            db: Db::open(&door_dir).map_err(door_failed)?,
            door_dir: door_dir.clone(),
        };

        // The file as it stands before a step is taken, on both, made durable once.
        let mut trace = Trace::new(shape);
        for commit in trace.load() {
            let plan = both.elmdb.plan_of_a_load(&commit).map_err(failed)?;
            both.elmdb.run(&plan).map_err(failed)?;
            door::run(&both.db, &plan).map_err(failed)?;
        }
        both.seal.seal(&env).map_err(failed)?;
        both.db.wait_durable(both.db.committed()).map_err(door_failed)?;
        let loaded = Sizes::of(&lmdb_dir, &door_dir).map_err(failed)?;

        // A row's plans are made before any is run, each once and in the order it is run in on each: making one
        // reads nothing of LMDB's file.
        let mut steps = |sealed: bool| -> io::Result<(Timing, Timing)> {
            let mut half = || -> io::Result<Vec<Plan>> {
                (0..STEP_SETTLING + STEP_ROUNDS / PASSES).map(|_| both.elmdb.plan(&trace.step())).collect()
            };
            let halves = [half()?, half()?];
            let row = passes::alone(&mut Asked { both: &mut both, sealed }, [&halves[0], &halves[1]], STEP_SETTLING)?;
            Ok((Timing::of(row.lmdb), Timing::of(row.door)))
        };
        // Each store comes slow from the load, for longer than a pass's settling: by pass, LMDB's steps took 2.22
        // and then 1.10 ms and the door's 1.40 and then 1.04 (run 49065624935, `docs/track.md` W16). So the first
        // row is run once whole and not kept.
        steps(false).map_err(failed)?;
        let (step_lmdb, step_door) = steps(false).map_err(failed)?;
        let (step_lmdb_sealed, step_door_sealed) = steps(true).map_err(failed)?;
        let stepped = Sizes::of(&lmdb_dir, &door_dir).map_err(failed)?;

        let mut replies = |in_segments: bool, sealed: bool| -> io::Result<(Timing, Timing)> {
            let mut reply = || -> io::Result<Reply> {
                let commits =
                    if in_segments { trace.streamed_reply_as_the_app_writes_it() } else { trace.streamed_reply() };
                let mut plans =
                    commits.iter().map(|commit| both.elmdb.plan(commit)).collect::<io::Result<Vec<Plan>>>()?;
                let flushes = plans.split_off(1);
                Ok(Reply { message: plans.remove(0), flushes })
            };
            let mut half =
                || -> io::Result<Vec<Reply>> { (0..REPLY_SETTLING + REPLIES / PASSES).map(|_| reply()).collect() };
            let halves = [half()?, half()?];
            let row = passes::alone(&mut Asked { both: &mut both, sealed }, [&halves[0], &halves[1]], REPLY_SETTLING)?;
            Ok((Timing::of(row.lmdb), Timing::of(row.door)))
        };
        let (app_lmdb, app_door) = replies(true, false).map_err(failed)?;
        let (app_lmdb_sealed, app_door_sealed) = replies(true, true).map_err(failed)?;
        let (plain_lmdb, plain_door) = replies(false, false).map_err(failed)?;
        let (plain_lmdb_sealed, plain_door_sealed) = replies(false, true).map_err(failed)?;

        // The reply as the exemplar writes one on the door: each flush a commit that appends what arrived to the
        // message's text, and nothing else. It is the door's alone, since LMDB has no append.
        let flushes = u64::from(shape.reply_flushes);
        let appended = |db: &Db, sealed: bool| -> Result<Timing, Wrong> {
            let mut samples = Vec::new();
            for reply in 0..REPLY_SETTLING + REPLIES {
                let message = format!("reply/{sealed}/{reply}").into_bytes();
                db.write(|tx| tx.append(b"messages", &message, b""))?;
                let began = Instant::now();
                for n in 0..flushes {
                    let arrived = flush(n);
                    let ((), commit) = db.write(|tx| tx.append(b"messages", &message, &arrived).map(|_| ()))?;
                    if sealed && db.wait_durable(commit.seq)? != Durability::Durable {
                        return Err(Wrong::Found("a flush was not answered durable".to_string()));
                    }
                }
                if reply >= REPLY_SETTLING {
                    samples.push(began.elapsed());
                }
            }
            Ok(Timing::of(samples))
        };
        both.rest().map_err(failed)?;
        let exemplar = appended(&both.db, false).map_err(wrong)?;
        both.rest().map_err(failed)?;
        let exemplar_sealed = appended(&both.db, true).map_err(wrong)?;
        let page = env.page_size();
        drop(both);
        drop(env);
        let _ = fs::remove_dir_all(lmdb_dir.parent().expect("it is in a directory of its own"));

        let handlers = shape.step_handlers;
        // Each row read both ways; a record holds its claim's three and has the other three beside them.
        let unsynced = |what: &str, lmdb: Timing, door: Timing| match of {
            Of::Unsynced => Beside::within(UNSYNCED_WITHIN, what, lmdb, door),
            Of::Durable => Beside::apart(what, lmdb, door),
        };
        let durable = |what: &str, lmdb: Timing, door: Timing| match of {
            Of::Durable => Beside::faster(what, lmdb, door),
            Of::Unsynced => Beside::apart(what, lmdb, door),
        };
        let figures = [
            unsynced(&format!("A step of {handlers} handlers, nothing synced"), step_lmdb, step_door),
            durable(&format!("A step of {handlers} handlers, made durable"), step_lmdb_sealed, step_door_sealed),
            unsynced("A reply as the app writes one, nothing synced", app_lmdb, app_door),
            durable("A reply as the app writes one, made durable at every flush", app_lmdb_sealed, app_door_sealed),
            unsynced("A reply appended to, nothing synced", plain_lmdb, plain_door),
            durable("A reply appended to, made durable at every flush", plain_lmdb_sealed, plain_door_sealed),
        ];
        let (id, says, held_by) = match of {
            Of::Durable => (
                "speed.step-and-reply-durable",
                "The step and the streamed reply, as their exemplars and each made durable, are faster than LMDB's \
                 baselines for them.",
                "the door's less than LMDB's".to_string(),
            ),
            Of::Unsynced => (
                "speed.step-and-reply-unsynced",
                "The step and the streamed reply, as their exemplars and with nothing synced, take no more than two \
                 and a half times LMDB's baselines for them.",
                format!(
                    "the door's no more than {:.1} times LMDB's",
                    f64::from(UNSYNCED_WITHIN.0) / f64::from(UNSYNCED_WITHIN.1)
                ),
            ),
        };
        let reading = figures.iter().map(Beside::said).collect::<Vec<_>>().join("; ");
        // The row not kept, and the two that are.
        let steps = 3 * PASSES * (STEP_SETTLING + STEP_ROUNDS / PASSES);
        let sizes = [
            loaded.held("The data file after the load"),
            stepped.held(&format!("The data file after {steps} steps")),
            stepped.grown(loaded, &format!("What {steps} steps grew the data file by")),
        ];
        let record = Record::new(
            id,
            says,
            &format!(
                "{reading}. A reply of {flushes} flushes as the exemplar writes one, each an append and nothing \
                 else, took {} on the door, and {} made durable at every flush.",
                say(exemplar.median()),
                say(exemplar_sealed.median())
            ),
            &format!(
                "On each, what `baseline.step` and `baseline.streamed-reply` read of LMDB: what elmdb asked of LMDB \
                 for a step of {handlers} handlers in three nested units, and for each flush of a reply of \
                 {flushes} as the app writes one and appended to, each made by the trace and planned once before \
                 the clock starts, and the same plan run on both. On the door each of elmdb's databases is a tree \
                 under its name and each child transaction a nested unit (`crates/measure/src/door.rs`). A step is \
                 timed from beginning its write to its commit, and made durable to the return of what makes it \
                 durable: on LMDB elmdb's seal of a strict commit, on the door `Db::wait_durable`. A reply is the sum \
                 of its flushes; the commit that makes the message is not timed. Each is timed with the other at \
                 rest, since what one leaves for the system to write back, and its checkpoints, otherwise fall in the \
                 other's time (`docs/track.md`, W16): a row is run in two halves, the first whole on LMDB and then \
                 whole on the door, the second on the door and then on LMDB, and before each of the four passes \
                 both are synced whole, off the clock (`crates/measure/src/passes.rs`). {STEP_ROUNDS} steps are kept \
                 of each row, the first {STEP_SETTLING} of each pass left out, and {REPLIES} replies, the first \
                 {REPLY_SETTLING} of each pass left out. The first row is run once whole before it and not kept, \
                 each store coming slow from the load for longer than a pass's settling. The exemplar's reply is the door's alone: a message's text \
                 appended to with what arrived at each flush, of 40 to 120 bytes"
            ),
            command,
            conditions,
            &format!(
                "This is the same calls on both, under the same clock: what elmdb asked of LMDB, asked of the \
                 door. It is the store against the store, and elmdb's own work above it is on neither. Each figure \
                 of the claim is held to it by its median, {held_by}; the spread is in its row. The rows the claim \
                 is not of are read by the same run and are another record's to hold. The exemplar's reply writes \
                 less than either lowering, since it keeps no index on the text and sets nothing whole, so it is \
                 not held to the claim here: it is the reply as a caller on the door would write one, beside what \
                 the same work costs on both."
            ),
        )
        .with("What was timed", "Asked", &format!("elmdb at `{ELMDB}`, as `baseline.step` and `baseline.streamed-reply` follow it; `Shape::APACK`, seed {:#x}", shape.seed))
        .with("Asked", "The exemplar's reply", &format!("Appended to, nothing synced: {}. Made durable at every flush: {}", exemplar.phrase(), exemplar_sealed.phrase()))
        .with(
            "The exemplar's reply",
            "The data files",
            "Each is held as well: a door faster than LMDB that grows its file without bound is not the store the \
             claim is of. LMDB's `data.mdb` and the door's `data`, read after the load is made durable and after \
             the steps: the door's no longer than LMDB's and a quarter of it, and what the steps grew it by no more \
             than they grew LMDB's, a quarter of LMDB's besides, and 16 MiB",
        );
        let held_too: Vec<Held> = figures.iter().map(Held::from).chain(sizes).collect();
        held_all(about(record, Some(page), repository), &held_too)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn timing(micros: u64) -> Timing {
            Timing::of(vec![Duration::from_micros(micros); 3])
        }

        fn record() -> Record {
            let conditions = Conditions {
                machine: String::new(),
                system: String::new(),
                cores: 1,
                load: None,
                commit: String::new(),
                changed: false,
                day: String::new(),
            };
            Record::new(
                "a.claim",
                "It says.",
                "A reading.",
                "What was timed.",
                "a command",
                &conditions,
                "What it shows.",
            )
        }

        /// The durable record's unsynced step, at 1.7 of LMDB's: in the record, never said to hold, and no reason
        /// to refuse it.
        #[test]
        fn a_row_apart_from_the_claim_is_not_said_to_hold_and_refuses_nothing() {
            let apart = Beside::apart("A step, nothing synced", timing(391), timing(671));
            assert!(apart.row().ends_with("Not held to this claim."), "{}", apart.row());
            assert!(!apart.row().contains("It holds"), "{}", apart.row());
            let written = held(record(), &[Beside::faster("A step, made durable", timing(10), timing(6)), apart])
                .unwrap_or_else(|refused| panic!("refused: {refused}"))
                .markdown();
            assert!(written.contains("Not held to this claim."), "{written}");
            assert_eq!(written.matches("It holds.").count(), 1, "{written}");
        }

        /// A row of the claim that does not hold refuses the record and is named, whatever stands apart.
        #[test]
        fn a_row_of_the_claim_that_fails_refuses_the_record() {
            let refused = held(
                record(),
                &[
                    Beside::faster("A step, made durable", timing(10), timing(10)),
                    Beside::apart("A step, nothing synced", timing(10), timing(6)),
                ],
            )
            .map(|record| record.markdown())
            .expect_err("a durable step no faster than LMDB's holds nothing");
            assert!(refused.contains("Not held: A step, made durable."), "{refused}");
        }

        /// The bound is two and a half times, and is met at it and not a part past it.
        #[test]
        fn nothing_synced_is_held_to_two_and_a_half_times() {
            let stands = |door| Beside::within(UNSYNCED_WITHIN, "A reply", timing(1_000), timing(door)).stands;
            assert!(stands(2_500) == Stands::Holds);
            assert!(stands(1_930) == Stands::Holds);
            assert!(stands(2_501) == Stands::Fails);
        }
    }
}
