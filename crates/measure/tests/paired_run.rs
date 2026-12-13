//! The paired measure run whole, two processes of this build taking turns, on the trace's file at a hundredth of
//! its size: every pair asked for is printed, both sides were asked the same, and the pairs are read.
#![cfg(unix)]

use std::process::Command;

fn run(row: &str, pairs: usize) -> String {
    let program = env!("CARGO_BIN_EXE_hardwood-measure");
    let ran = Command::new(program)
        .args(["paired", program, program, row, &pairs.to_string(), "small"])
        .output()
        .expect("the program is run");
    assert!(ran.status.success(), "{row}: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8(ran.stdout).expect("it prints text")
}

/// A row run in pairs that take turns and are asked the same.
fn taken_in_turns(row: &str) {
    let said = run(row, 44);
    let pairs: Vec<Vec<&str>> =
        said.lines().filter_map(|line| line.strip_prefix("PAIR ")).map(|line| line.split(' ').collect()).collect();
    assert_eq!(pairs.len(), 44, "{row}: {said}");
    for (at, pair) in pairs.iter().enumerate() {
        let [nth, a, b, first, asked, _] = pair[..] else { panic!("{row}: {pair:?}") };
        assert_eq!(nth.parse(), Ok(at), "{row}: {said}");
        assert!(a.parse::<u64>().expect("a time") > 0 && b.parse::<u64>().expect("a time") > 0, "{row}: {said}");
        // Twenty pairs are dropped, an even count, so the first kept has `a` first; and they alternate.
        assert_eq!(first, if at % 2 == 0 { "a" } else { "b" }, "{row}: {said}");
        assert!(asked.parse::<u64>().expect("a count") > 0, "{row}: {said}");
    }
    assert!(said.contains(&format!("READ {row} every pair: 44 pairs, median ")), "{row}: {said}");
    assert!(said.contains(&format!("READ {row} the trace's file at a hundredth of its size")), "{row}: {said}");
    assert!(said.contains(&format!("READ {row} a build against itself")), "{row}: {said}");
}

#[test]
fn steps_are_run_in_pairs_that_take_turns_and_are_asked_the_same() {
    taken_in_turns("step");
}

#[test]
fn a_reply_as_the_app_writes_one_is_run_in_pairs_that_take_turns_and_are_asked_the_same() {
    taken_in_turns("app");
}

#[test]
fn a_reply_appended_to_is_run_in_pairs_that_take_turns_and_are_asked_the_same() {
    taken_in_turns("appended");
}

#[test]
fn what_is_not_a_row_or_a_count_is_refused_and_nothing_is_started() {
    let program = env!("CARGO_BIN_EXE_hardwood-measure");
    for args in [vec!["paired", program, program, "reply", "4"], vec!["paired", program, program, "step", "many"]] {
        let ran = Command::new(program).args(&args).output().expect("the program is run");
        assert!(!ran.status.success(), "{args:?}");
        assert!(ran.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn a_side_that_is_not_one_stops_the_driver() {
    let program = env!("CARGO_BIN_EXE_hardwood-measure");
    let ran = Command::new(program).args(["paired", program, "true", "step", "4", "small"]).output();
    let ran = ran.expect("the program is run");
    assert!(!ran.status.success());
    assert!(String::from_utf8_lossy(&ran.stderr).contains("where it would say it is warm"));
}

#[test]
fn what_drivers_printed_is_read_against_the_floor() {
    let program = env!("CARGO_BIN_EXE_hardwood-measure");
    let dir = std::env::temp_dir().join(format!("hardwood-paired-read-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("it is made");
    // Sixty pairs each: `a` against itself at 0.99 and 1.01, and against `b` at 0.9 and at 1.0.
    let file = |name: &str, b: u64| {
        let lines: Vec<String> =
            (0..60).map(|at| format!("PAIR {at} 1000 {b} {} 9 --", if at % 2 == 0 { "a" } else { "b" })).collect();
        let path = dir.join(name);
        std::fs::write(&path, format!("==== a row\n{}\nREAD a row\n", lines.join("\n"))).expect("it is written");
        path.to_str().expect("a path of text").to_string()
    };
    let (low, high) = (file("low", 990), file("high", 1010));
    let read = |against: &str| {
        let ran = Command::new(program).args(["paired-read", against, &low, &high]).output().expect("it is run");
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        String::from_utf8(ran.stdout).expect("it prints text")
    };
    let faster = read(&file("faster", 900));
    assert!(faster.contains("CLEARS b over a is 0.9000, past the floor by -0.0900"), "{faster}");
    assert!(faster.contains("median 0.9900") && faster.contains("median 1.0100"), "{faster}");
    let same = read(&file("same", 1000));
    assert!(same.contains("WITHIN b over a is 1.0000"), "{same}");
    // Past a floor that is not as near to one as was written nothing is read, and why is said: sixty pairs at 1.2.
    let far = file("far", 1200);
    let ran = Command::new(program).args(["paired-read", &low, &far]).output().expect("it is run");
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(
        said.contains("NOT TAKEN b over a reads 0.9900 and is not a reading: floor 1: the median is 1.2000"),
        "{said}"
    );
    assert!(!said.contains("CLEARS") && !said.contains("WITHIN"), "{said}");
    // A file with no pair in it, and one that is not there, are refused.
    std::fs::write(dir.join("none"), "READ nothing\n").expect("it is written");
    for missing in ["none", "nowhere"] {
        let path = dir.join(missing);
        let ran = Command::new(program).args(["paired-read", path.to_str().expect("text"), &low]).output();
        assert!(!ran.expect("it is run").status.success(), "{missing}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
