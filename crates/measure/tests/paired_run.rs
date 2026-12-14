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
        // Of 44 things along a ring of four, three pairs each: of eight things each pair is kept six times.
        for (which, kept) in [("floor-a", 33), ("floor-b", 33), ("read", 66)] {
            let start = format!("PAIR {row} {which} ");
            let pairs: Vec<Vec<&str>> = said
                .lines()
                .filter_map(|line| line.strip_prefix(&start))
                .map(|line| line.split(' ').collect())
                .collect();
            assert_eq!(pairs.len(), kept, "{row} {which}: {said}");
            let mut firsts = [0_usize, 0];
            for pair in &pairs {
                let [nth, a, b, first, asked, _, place] = pair[..] else { panic!("{row}: {pair:?}") };
                assert!(["0", "1", "2"].contains(&place), "{row}: {said}");
                assert!(nth.parse::<usize>().expect("a thing's number") < 44, "{row}: {said}");
                assert!(
                    a.parse::<u64>().expect("a time") > 0 && b.parse::<u64>().expect("a time") > 0,
                    "{row}: {said}"
                );
                firsts[usize::from(first == "b")] += 1;
                assert!(first == "a" || first == "b", "{row}: {said}");
                assert!(asked.parse::<u64>().expect("a count") > 0, "{row}: {said}");
            }
            // Either side first about as often: 44 things are five rounds of eight and four more.
            assert!(firsts[0].abs_diff(firsts[1]) <= 4, "{row} {which}: {firsts:?}");
        }
        for (what, kept) in [("a against itself", 33), ("b against itself", 33), ("a against b", 66)] {
            assert!(said.contains(&format!("READ {row} every pair {what}: {kept} pairs, median ")), "{row}: {said}");
        }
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

/// A log of two hundred things of a row: each floor's pairs at `floor` over 1000 and the reading's at `read`, one
/// more at every other.
fn log(name: &str, floor: u64, read: u64) -> String {
    let mut lines = vec!["==== a log".to_string()];
    for at in 0..200 {
        let first = if at % 2 == 0 { "a" } else { "b" };
        lines.push(format!("2026-12-13T00:00:00Z PAIR step floor-a {at} 1000 {} {first} 9 --", floor + at % 2));
        lines.push(format!("2026-12-13T00:00:00Z PAIR step floor-b {at} 1000 {} {first} 9 --", floor + at % 2));
        lines.push(format!("2026-12-13T00:00:00Z PAIR step read {at} 1000 {} {first} 9 --", read + at % 2));
    }
    let path = std::env::temp_dir().join(format!("hardwood-paired-read-{}-{name}", std::process::id()));
    std::fs::write(&path, lines.join("\n")).expect("it is written");
    path.to_str().expect("a path of text").to_string()
}

#[test]
fn a_log_is_read_against_its_floors_and_not_past_one_that_fails() {
    let read = |path: &str| {
        let ran = Command::new(PROGRAM).args(["paired-read", path]).output().expect("it is run");
        let _ = std::fs::remove_file(path);
        (ran.status.success(), String::from_utf8(ran.stdout).expect("it prints text"))
    };
    // Lines as a workflow's log has them, a time before each. Two hundred pairs at the spread written, 0.15, are
    // told apart past 5.6 in a hundred: three errors of the difference of two medians of them.
    let (ok, faster) = read(&log("faster", 1000, 900));
    assert!(
        ok && faster.contains("CLEARS step every pair: b over a is 0.9005, past what tells it by -0.04"),
        "{faster}"
    );
    let (ok, near) = read(&log("near", 1000, 950));
    assert!(ok && near.contains("WITHIN step every pair: b over a is 0.9505"), "{near}");
    // Past a floor that is not as near to one as was written nothing is read, and why is said.
    let (ok, far) = read(&log("far", 1200, 900));
    assert!(
        ok && far.contains("NOT TAKEN step every pair: b over a reads 0.9005: floor 1: the median is 1.2005"),
        "{far}"
    );
    assert!(far.contains("floor 2: the median is 1.2005"), "{far}");
    assert!(!far.contains("CLEARS") && !far.contains("WITHIN"), "{far}");
    // A file with no pair in it, and one that is not there, are refused.
    let none = std::env::temp_dir().join(format!("hardwood-paired-read-{}-none", std::process::id()));
    std::fs::write(&none, "READ nothing\n").expect("it is written");
    assert!(!read(none.to_str().expect("text")).0);
    assert!(!read("/nowhere/at/all").0);
}
