//! The library `examples/in_a_host.rs` is built as, built by the test that loads it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where the library lies, built from the sources as they are now. A run of `cargo test` that names one test builds no
/// example, and would load what an earlier one left or find nothing; and where cargo lays an example out is its own
/// affair, so it is asked. It is built as the test was, so that a run in release loads a library built in release.
pub fn built() -> PathBuf {
    let name = if cfg!(target_vendor = "apple") { "libin_a_host.dylib" } else { "libin_a_host.so" };
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).parent().expect("it is in the target directory");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["build", "--package", "hardwood-probes", "--example", "in_a_host", "--message-format", "json"])
        .args(cfg!(not(debug_assertions)).then_some("--release"))
        .arg("--target-dir")
        .arg(target)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stderr(Stdio::inherit())
        .output()
        .expect("cargo runs");
    assert!(output.status.success(), "the library is built");
    // Each file it made is a string of what it says, and no path here has a character that is written another way in one.
    let said = String::from_utf8(output.stdout).expect("it is text");
    let file = said.split('"').find(|part| Path::new(part).file_name().is_some_and(|file| file == name));
    PathBuf::from(file.unwrap_or_else(|| panic!("cargo names {name}: {said}")))
}
