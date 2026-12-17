//! The map's fault handler (`crates/sys/src/mapped.rs`) inside the hosts a database is opened in: Node and Electron.
//!
//! Each puts handlers of its own for the signals a fault is. V8 makes a WebAssembly read past its memory a fault, which
//! it answers as an error; Electron's crash reporter takes a fault for a crash. What is held is that each has what is
//! its own, whichever came first: a fault of the copy is an error and the host goes on, and any other does what it does
//! in that host with no database open. What that is is found in each by the same case with no library loaded, since not
//! every one makes an error of a WebAssembly read past its memory: on Linux Electron does only in a process it starts
//! once its crash reporter is started, and anywhere else ends by it.
//!
//! **What is not so:** on Linux a crash reporter started in a process after the kernel's handler is in place gets each
//! fault before it, and reports a crash where a read answers an error and the process goes on. So a process that opens a
//! database starts its crash reporter first. One that Electron starts for another has it from its beginning.
//!
//! The cases are `hosts/case.cjs`, over the library `examples/in_a_host.rs` is built as. A host is a program this
//! repository does not have, so each test is run where one is named: `HARDWOOD_NODE` and `HARDWOOD_ELECTRON` are the
//! programs, and `.github/workflows/hosts.yml` runs both on both systems.
#![cfg(unix)]

use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// What came of a case: the status the host ended with, and all it said.
struct Ended {
    code: Option<i32>,
    signal: Option<i32>,
    said: String,
}

impl Ended {
    fn well(&self) -> bool {
        self.code == Some(0)
    }

    /// The line of what it said that begins with `word`, without it.
    fn line(&self, word: &str) -> Option<&str> {
        self.said.lines().find_map(|line| line.strip_prefix(word)).map(str::trim)
    }
}

/// The library, under a name a host loads.
fn library() -> PathBuf {
    let built = std::env::current_exe().expect("it is known");
    let examples = built.parent().and_then(Path::parent).expect("it is in `deps`").join("examples");
    let name = if cfg!(target_vendor = "apple") { "libin_a_host.dylib" } else { "libin_a_host.so" };
    let to = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("in_a_host-{}.node", std::process::id()));
    if !to.exists() {
        std::fs::copy(examples.join(name), &to).expect("`cargo build -p hardwood-probes --example in_a_host` made it");
    }
    to
}

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("hosts").join(name)
}

/// The host named by `variable`, run with `args` and waited for: a fault taken again and again would never end, and is
/// ended here.
fn run(variable: &str, args: &[&std::ffi::OsStr]) -> Ended {
    let host = std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} names the host"));
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{variable}-{}", std::process::id()));
    let file = std::fs::File::create(&out).expect("it is made");
    let mut child = Command::new(host)
        .args(args)
        .stdin(Stdio::null())
        .stdout(file.try_clone().expect("it is there"))
        .stderr(file)
        .spawn()
        .expect("the host starts");
    let began = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("it is waited for") {
            break Some(status);
        }
        if began.elapsed() > Duration::from_secs(120) {
            let _ = (child.kill(), child.wait());
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut said = String::from_utf8_lossy(&std::fs::read(&out).expect("it is read")).into_owned();
    if status.is_none() {
        said.push_str("\n(ended here: it did not end in two minutes)");
    }
    let _ = std::fs::remove_file(out);
    Ended { code: status.and_then(|status| status.code()), signal: status.and_then(|status| status.signal()), said }
}

fn in_node(case: &str) -> Ended {
    run("HARDWOOD_NODE", &[script("case.cjs").as_os_str(), library().as_os_str(), case.as_ref()])
}

fn in_electron(inside: &str, reporter: &str, case: &str) -> Ended {
    let (script, library) = (script("electron.cjs"), library());
    run(
        "HARDWOOD_ELECTRON",
        &[
            "--no-sandbox".as_ref(),
            script.as_os_str(),
            inside.as_ref(),
            reporter.as_ref(),
            library.as_os_str(),
            case.as_ref(),
        ],
    )
}

/// The cases in which the host has faults of its own between those of the copy: each goes on where the host does with no
/// library loaded, and ends as it does where it ends.
const WITH_TRAPS: [&str; 3] = ["trap", "threads", "unloaded"];

// holds: os.fault-in-a-host
#[test]
#[ignore = "a host: hosts.yml runs it"]
fn a_fault_in_node_is_whose_it_is() {
    let mut wrong = Vec::new();
    let mut said = |case: &str, right: bool, ended: &Ended| {
        println!("node, {case}: {:?} {:?}", ended.code, ended.signal);
        if !right {
            wrong.push(format!("node, {case}: {:?} {:?}\n{}", ended.code, ended.signal, ended.said));
        }
    };
    for case in ["copy", "trapWithout", "trap", "threads", "unloaded"] {
        let ended = in_node(case);
        said(case, ended.well(), &ended);
    }
    let (with, without) = (in_node("elsewhere"), in_node("elsewhereWithout"));
    let faulted = matches!(without.signal, Some(libc::SIGSEGV | libc::SIGBUS));
    said("elsewhere, with no handler", faulted, &without);
    said("elsewhere", with.signal == without.signal && with.code == without.code, &with);
    let trap = in_node("trapIsAFault");
    said("that a trap is a fault", matches!(trap.signal, Some(libc::SIGSEGV | libc::SIGBUS)), &trap);
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

// holds: os.fault-in-a-host
#[test]
#[ignore = "a host: hosts.yml runs it"]
fn a_fault_in_electron_is_whose_it_is() {
    let mut wrong = Vec::new();
    for inside in ["main", "utility"] {
        for reporter in ["none", "before", "after"] {
            let mut said = |case: &str, right: bool, ended: &Ended| {
                let (last, reports) = (ended.line("SAID"), ended.line("REPORTED"));
                let how = format!("{:?} {:?}, said {last:?}, reported {reports:?}", ended.code, ended.signal);
                println!("electron, {inside}, reporter {reporter}, {case}: {how}");
                if !right {
                    wrong.push(format!("electron, {inside}, reporter {reporter}, {case}: {how}\n{}", ended.said));
                }
            };
            let well = |ended: &Ended| ended.well() && ended.line("SAID").is_some_and(|said| said.starts_with("as it"));
            let ends = |ended: &Ended| (ended.code, ended.signal, ended.line("SAID").map(str::to_string));
            let copy = in_electron(inside, reporter, "copy");
            let first = cfg!(target_os = "linux") && (inside, reporter) == ("main", "after");
            said("copy", well(&copy) && copy.line("REPORTED") == Some(if first { "1" } else { "0" }), &copy);
            let alone = in_electron(inside, reporter, "trapWithout");
            let goes_on = well(&alone);
            said("a trap, with no library", goes_on || cfg!(target_os = "linux"), &alone);
            for case in WITH_TRAPS {
                let ended = in_electron(inside, reporter, case);
                let right = ends(&ended) == ends(&alone) && (first || ended.line("REPORTED") == alone.line("REPORTED"));
                said(case, right, &ended);
            }
            let (with, without) =
                (in_electron(inside, reporter, "elsewhere"), in_electron(inside, reporter, "elsewhereWithout"));
            said("elsewhere, with no handler", inside == "utility" || !without.well(), &without);
            said("elsewhere", ends(&with) == ends(&without), &with);
            let trap = in_electron(inside, reporter, "trapIsAFault");
            let faulted = !trap.well() || trap.line("SAID").is_some_and(|said| !said.starts_with("as it should"));
            said("that a trap is a fault", faulted, &trap);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}
