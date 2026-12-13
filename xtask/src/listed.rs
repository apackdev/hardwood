//! Every test file is compiled. A crate whose manifest turns `autotests` off builds only the `[[test]]` targets it
//! names, so a file under its `tests/` that none of them names, as a target of its own or as a module of one, is
//! never compiled and its tests never run, and nothing says so. This says so, by what `compiled.rs` finds.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::Outcome;

/// Each crate under `crates/` whose manifest turns `autotests` off: every `tests/*.rs`, and every `tests/*/main.rs`,
/// is a `[[test]]` target's path or a module of one.
pub fn check(root: &Path) -> Outcome {
    let mut problems = Vec::new();
    let Ok(crates) = fs::read_dir(root.join("crates")) else {
        return Err(vec!["crates/ cannot be read".to_string()]);
    };
    let mut dirs: Vec<_> = crates.filter_map(Result::ok).map(|entry| entry.path()).collect();
    dirs.sort();
    for dir in dirs {
        let Ok(manifest) = fs::read_to_string(dir.join("Cargo.toml")) else { continue };
        if !manifest.lines().any(|line| line.split('#').next().unwrap_or("").trim() == "autotests = false") {
            continue;
        }
        let name = dir.strip_prefix(root).unwrap_or(&dir).display().to_string().replace('\\', "/");
        let compiled = crate::compiled::of_crate(root, &name);
        for file in test_files(&dir) {
            if !compiled.contains_key(&format!("{name}/{file}")) {
                problems.push(format!(
                    "{name}/{file} is named by no [[test]] of {name}/Cargo.toml, as its path or a module of one: \
                     with autotests off it is never compiled"
                ));
            }
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(problems) }
}

/// What cargo would make a test binary of with `autotests` on: `tests/*.rs`, and `tests/*/main.rs`.
fn test_files(dir: &Path) -> BTreeSet<String> {
    let mut files = BTreeSet::new();
    let Ok(entries) = fs::read_dir(dir.join("tests")) else { return files };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_file() && name.ends_with(".rs") {
            files.insert(format!("tests/{name}"));
        } else if path.join("main.rs").is_file() {
            files.insert(format!("tests/{name}/main.rs"));
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::check;

    const OFF: &str = "[package]\nname = \"hardwood-kernel\"\nautotests = false # one binary\n\n[[test]]\nname = \"all\"\npath = \"tests/all.rs\"\n";

    /// A repository of one crate with these files under it, written to a directory of its own under the build's.
    fn repository(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/xtask-listed").join(name);
        let _ = fs::remove_dir_all(&root);
        for (path, text) in files {
            let path = root.join("crates/kernel").join(path);
            fs::create_dir_all(path.parent().expect("it is in a directory")).expect("the directory is made");
            fs::write(path, text).expect("written");
        }
        root
    }

    #[test]
    fn every_file_a_module_of_a_target_or_a_target_of_its_own_passes() {
        let all = "#[path = \"helper/mod.rs\"]\nmod helper;\n#[path = \"tree.rs\"]\nmod tree;\n";
        let manifest = format!("{OFF}\n[[test]]\nname = \"heap\"\npath = \"tests/heap.rs\"\n");
        let root = repository(
            "listed",
            &[
                ("Cargo.toml", &manifest),
                ("tests/all.rs", all),
                ("tests/tree.rs", "#[test]\nfn it() {}\n"),
                ("tests/heap.rs", "#[test]\nfn it() {}\n"),
                ("tests/helper/mod.rs", "pub fn help() {}\n"),
            ],
        );
        assert_eq!(check(&root), Ok(()));
    }

    #[test]
    fn a_file_no_target_names_fails_and_says_which() {
        let root = repository(
            "unlisted",
            &[
                ("Cargo.toml", OFF),
                ("tests/all.rs", "#[path = \"tree.rs\"]\nmod tree;\n"),
                ("tests/tree.rs", "#[test]\nfn it() {}\n"),
                ("tests/vouched.rs", "#[test]\nfn it() {}\n"),
                ("tests/apart/main.rs", "#[test]\nfn it() {}\n"),
            ],
        );
        let problems = check(&root).expect_err("two files are named by nothing");
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].starts_with("crates/kernel/tests/apart/main.rs is named by no [[test]]"), "{problems:?}");
        assert!(problems[1].starts_with("crates/kernel/tests/vouched.rs is named by no [[test]]"), "{problems:?}");
    }

    #[test]
    fn a_module_named_only_in_a_comment_or_by_another_key_is_not_listed() {
        let all = "// #[path = \"tree.rs\"]\n#[doc = \"tree.rs\"]\nmod tree_doc {}\n";
        let root = repository(
            "commented",
            &[("Cargo.toml", OFF), ("tests/all.rs", all), ("tests/tree.rs", "#[test]\nfn it() {}\n")],
        );
        assert_eq!(check(&root).map_err(|problems| problems.len()), Err(1));
    }

    #[test]
    fn a_crate_with_autotests_on_is_left_to_cargo() {
        let root = repository(
            "on",
            &[("Cargo.toml", "[package]\nname = \"hardwood-kernel\"\n"), ("tests/tree.rs", "#[test]\nfn it() {}\n")],
        );
        assert_eq!(check(&root), Ok(()));
    }
}
