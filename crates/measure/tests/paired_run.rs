//! The paired measure run whole, four processes of this build taking turns, on the trace's file at a hundredth of
//! its size: every pair asked for is printed for every row, all sides were asked the same, and the pairs are read.
#![cfg(unix)]

use std::process::Command;

const PROGRAM: &str = env!("CARGO_BIN_EXE_hardwood-measure");

#[test]
fn every_row_is_run_by_four_sides_in_turn_and_read_against_the_floor() {
    let ran = Command::new(PROGRAM)
        .args(["paired", PROGRAM, PROGRAM, "step,app,appended", "44", "small"])
        .output()
        .expect("the program is run");
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let said = String::from_utf8(ran.stdout).expect("it prints text");
    assert!(said.contains("READ the trace's file at a hundredth of its size"), "{said}");
    for row in ["step", "app", "appended"] {
        for which in ["floor", "read"] {
            let start = format!("PAIR {row} {which} ");
            let pairs: Vec<Vec<&str>> = said
                .lines()
                .filter_map(|line| line.strip_prefix(&start))
                .map(|line| line.split(' ').collect())
                .collect();
            assert_eq!(pairs.len(), 44, "{row} {which}: {said}");
            for (at, pair) in pairs.iter().enumerate() {
                let [nth, a, b, first, asked, _] = pair[..] else { panic!("{row}: {pair:?}") };
                assert_eq!(nth.parse(), Ok(at), "{row}: {said}");
                assert!(
                    a.parse::<u64>().expect("a time") > 0 && b.parse::<u64>().expect("a time") > 0,
                    "{row}: {said}"
                );
                // The round not kept is twelve things, an even count: the first kept has `a` first, and they turn.
                assert_eq!(first, if at % 2 == 0 { "a" } else { "b" }, "{row}: {said}");
                assert!(asked.parse::<u64>().expect("a count") > 0, "{row}: {said}");
            }
        }
        assert!(said.contains(&format!("READ {row} a against itself: 44 pairs, median ")), "{row}: {said}");
        assert!(said.contains(&format!("READ {row} a against b: 44 pairs, median ")), "{row}: {said}");
        let verdicts = ["CLEARS", "WITHIN", "NOT TAKEN"].map(|verdict| format!("{verdict} {row} every pair: "));
        assert_eq!(verdicts.iter().filter(|verdict| said.contains(*verdict)).count(), 1, "{row}: {said}");
    }
    // What it printed, read again from a file, says the same.
    let log = std::env::temp_dir().join(format!("hardwood-paired-log-{}", std::process::id()));
    std::fs::write(&log, &said).expect("it is written");
    let again = Command::new(PROGRAM).args(["paired-read", log.to_str().expect("text")]).output().expect("it is run");
    let again = String::from_utf8(again.stdout).expect("it prints text");
    let judged = |text: &str| -> Vec<String> {
        let kept = |line: &&str| {
            ["READ step", "READ app", "CLEARS", "WITHIN", "NOT TAKEN"].iter().any(|start| line.starts_with(start))
        };
        text.lines().filter(kept).map(str::to_string).collect()
    };
    assert_eq!(judged(&again), judged(&said));
    assert!(!judged(&said).is_empty());
    let _ = std::fs::remove_file(&log);
}

#[test]
fn what_is_not_a_row_or_a_count_is_refused_and_nothing_is_started() {
    for args in [vec!["paired", PROGRAM, PROGRAM, "step,reply", "4"], vec!["paired", PROGRAM, PROGRAM, "step", "many"]]
    {
        let ran = Command::new(PROGRAM).args(&args).output().expect("the program is run");
        assert!(!ran.status.success(), "{args:?}");
        assert!(ran.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn a_side_that_is_not_one_stops_the_driver() {
    let ran = Command::new(PROGRAM).args(["paired", PROGRAM, "true", "step", "4", "small"]).output();
    let ran = ran.expect("the program is run");
    assert!(!ran.status.success());
    assert!(String::from_utf8_lossy(&ran.stderr).contains("where it would say it is loaded"));
}

/// A log of sixty things of a row: the floor's pairs at `floor` over 1000 and the reading's at `read`.
fn log(name: &str, floor: u64, read: u64) -> String {
    let mut lines = vec!["==== a log".to_string()];
    for at in 0..60 {
        let first = if at % 2 == 0 { "a" } else { "b" };
        lines.push(format!("2026-12-13T00:00:00Z PAIR step floor {at} 1000 {} {first} 9 --", floor + at % 2));
        lines.push(format!("2026-12-13T00:00:00Z PAIR step read {at} 1000 {} {first} 9 --", read + at % 2));
    }
    let path = std::env::temp_dir().join(format!("hardwood-paired-read-{}-{name}", std::process::id()));
    std::fs::write(&path, lines.join("\n")).expect("it is written");
    path.to_str().expect("a path of text").to_string()
}

#[test]
fn a_log_is_read_against_its_floor_and_not_past_one_that_fails() {
    let read = |path: &str| {
        let ran = Command::new(PROGRAM).args(["paired-read", path]).output().expect("it is run");
        let _ = std::fs::remove_file(path);
        (ran.status.success(), String::from_utf8(ran.stdout).expect("it prints text"))
    };
    // Lines as a workflow's log has them, a time before each.
    let (ok, faster) = read(&log("faster", 990, 900));
    assert!(ok && faster.contains("CLEARS step every pair: b over a is 0.9005, past the floor by -0.09"), "{faster}");
    let (ok, same) = read(&log("same", 990, 990));
    assert!(ok && same.contains("WITHIN step every pair: b over a is 0.9905"), "{same}");
    // Past a floor that is not as near to one as was written nothing is read, and why is said.
    let (ok, far) = read(&log("far", 1200, 900));
    assert!(
        ok && far.contains("NOT TAKEN step every pair: b over a reads 0.9005: floor 1: the median is 1.2005"),
        "{far}"
    );
    assert!(!far.contains("CLEARS") && !far.contains("WITHIN"), "{far}");
    // A file with no pair in it, and one that is not there, are refused.
    let none = std::env::temp_dir().join(format!("hardwood-paired-read-{}-none", std::process::id()));
    std::fs::write(&none, "READ nothing\n").expect("it is written");
    assert!(!read(none.to_str().expect("text")).0);
    assert!(!read("/nowhere/at/all").0);
}
