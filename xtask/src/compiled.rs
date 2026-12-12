//! What the compiler reads. A file of a crate is compiled when it is one of the crate's targets, named in its
//! manifest or found where cargo looks for one, or when a compiled file names it as a module: `mod name;`, at the
//! place Rust looks for it or at its `#[path]`. Anything else is text the compiler never sees, so a test in it never
//! runs and a mark in it holds nothing.
//!
//! Only a `mod` line that starts its line is read. One inside a block, `mod tests { mod case; }`, is not followed,
//! so the file it names is called not compiled: a mark there fails loudly rather than counting unseen.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Every compiled file, as a path from the repository's root with `/` between its parts, and the `cfg`s of the
/// `mod` lines on the way to it: none when some way reaches it on every system. One that `checked` says is of the
/// checked test build is not among them.
pub type Compiled = BTreeMap<String, Vec<String>>;

/// Whether a `cfg` holds in the checked test build, which every system's tests are run in: `test`, and
/// `debug_assertions`. What is compiled only under it is compiled wherever a mark is read as holding.
pub fn checked(cfg: &str) -> bool {
    matches!(cfg.trim(), "test" | "debug_assertions")
}

/// The crates whose files are compiled: each directory of `crates/` with a manifest, and `fuzz/`.
pub fn compiled(root: &Path) -> Compiled {
    let mut dirs: Vec<String> = fs::read_dir(root.join("crates"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| format!("crates/{}", entry.file_name().to_string_lossy()))
                .collect()
        })
        .unwrap_or_default();
    dirs.sort();
    dirs.push("fuzz".to_string());
    let mut compiled = Compiled::new();
    for dir in dirs {
        for (path, cfgs) in of_crate(root, &dir) {
            reached(&mut compiled, path, cfgs);
        }
    }
    compiled
}

/// What the crate in `root/dir` compiles. Nothing if it has no manifest.
pub fn of_crate(root: &Path, dir: &str) -> Compiled {
    let mut compiled = Compiled::new();
    let Ok(manifest) = fs::read_to_string(root.join(dir).join("Cargo.toml")) else { return compiled };
    // A target owns its directory: the modules it names without a `#[path]` are beside it.
    let mut stack: Vec<Module> =
        targets(root, dir, &manifest).into_iter().map(|path| Module { path, cfgs: Vec::new(), owns: true }).collect();
    // A file is walked again only when it is reached with fewer `cfg`s than before, so a cycle of `#[path]`s ends.
    while let Some(module) = stack.pop() {
        let Ok(text) = fs::read_to_string(root.join(&module.path)) else { continue };
        if !reached(&mut compiled, module.path.clone(), module.cfgs.clone()) {
            continue;
        }
        stack.extend(modules(&module, &text).into_iter().filter(|child| root.join(&child.path).is_file()));
    }
    compiled
}

/// Note that `path` is compiled under `cfgs`, keeping the fewest: whether that changed anything.
fn reached(compiled: &mut Compiled, path: String, cfgs: Vec<String>) -> bool {
    match compiled.get(&path) {
        Some(had) if had.len() <= cfgs.len() => false,
        _ => {
            compiled.insert(path, cfgs);
            true
        }
    }
}

/// The crate's targets: each `path` of its `[lib]`, `[[bin]]`, `[[test]]`, `[[bench]]` and `[[example]]`, its build
/// script, and what cargo finds for each kind it has not turned off. A target named a second time is one target.
fn targets(root: &Path, dir: &str, manifest: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut section = String::new();
    for line in manifest.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            section = line.to_string();
        } else if ["[lib]", "[[bin]]", "[[test]]", "[[bench]]", "[[example]]"].contains(&section.as_str())
            && let Some(path) = quoted_after(line, "path")
        {
            targets.push(format!("{dir}/{}", path.replace('\\', "/")));
        } else if section == "[package]"
            && let Some(path) = quoted_after(line, "build")
        {
            targets.push(format!("{dir}/{}", path.replace('\\', "/")));
        }
    }
    let on = |key: &str| {
        !manifest.lines().any(|line| {
            let line = line.split('#').next().unwrap_or("");
            line.split_once('=').is_some_and(|(left, right)| left.trim() == key && right.trim() == "false")
        })
    };
    for file in ["src/lib.rs", "src/main.rs", "build.rs"] {
        targets.push(format!("{dir}/{file}"));
    }
    for (key, kind) in
        [("autobins", "src/bin"), ("autotests", "tests"), ("autobenches", "benches"), ("autoexamples", "examples")]
    {
        if on(key) {
            targets.extend(found(root, &format!("{dir}/{kind}")));
        }
    }
    targets.retain(|path| root.join(path).is_file());
    targets.sort();
    targets.dedup();
    targets
}

/// What cargo makes a target of in `root/dir`: each `*.rs`, and each `*/main.rs`.
fn found(root: &Path, dir: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root.join(dir)) else { return Vec::new() };
    let mut found = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if path.is_file() && name.ends_with(".rs") {
            found.push(format!("{dir}/{name}"));
        } else if path.join("main.rs").is_file() {
            found.push(format!("{dir}/{name}/main.rs"));
        }
    }
    found
}

/// A file the compiler reads as a module, and how.
struct Module {
    path: String,
    cfgs: Vec<String>,
    /// Whether the modules it names without a `#[path]` are in its own directory, as a target's, a `mod.rs`'s and
    /// those of a file read at a `#[path]` are, and not in a directory named for it.
    owns: bool,
}

/// The modules `module` names: where Rust reads each, and the `cfg`s it is reached under. A `#[path]` is from the
/// file's own directory, whoever owns it.
fn modules(module: &Module, text: &str) -> Vec<Module> {
    let (parent, name) = module.path.rsplit_once('/').unwrap_or(("", &module.path));
    let base = match module.owns {
        true => parent.to_string(),
        false => format!("{parent}/{}", name.strip_suffix(".rs").unwrap_or(name)),
    };
    let mut modules = Vec::new();
    let (mut at, mut only) = (None, Vec::new());
    // An attribute is the item's however many blank lines or comments come between, so neither ends one.
    for line in text.lines().filter(|line| !line.trim().is_empty() && !line.starts_with("//")) {
        if let Some(path) = quoted_after(line, "#[path") {
            at = Some(path);
            continue;
        }
        if let Some(cfg) = line.strip_prefix("#[cfg(").and_then(|cfg| cfg.strip_suffix(")]")) {
            if !checked(cfg) {
                only.push(cfg.trim().to_string());
            }
            continue;
        }
        if line.starts_with("#[") {
            continue;
        }
        if let Some(declared) = declared(line) {
            let mut cfgs = module.cfgs.clone();
            cfgs.extend(only.iter().filter(|cfg| !module.cfgs.contains(cfg)).cloned());
            match &at {
                Some(at) => {
                    let path = normal(&format!("{parent}/{}", at.replace('\\', "/")));
                    modules.push(Module { path, cfgs, owns: true });
                }
                None => {
                    let path = format!("{base}/{declared}.rs");
                    modules.push(Module { path, cfgs: cfgs.clone(), owns: false });
                    modules.push(Module { path: format!("{base}/{declared}/mod.rs"), cfgs, owns: true });
                }
            }
        }
        (at, only) = (None, Vec::new());
    }
    modules
}

/// The module a line declares from another file: `mod name;`, `pub mod name;`, `pub(crate) mod name;`, at the
/// start of the line.
fn declared(line: &str) -> Option<&str> {
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = line.strip_prefix("pub").map_or(line, |rest| match rest.strip_prefix('(') {
        Some(rest) => rest.split_once(')').map_or(rest, |(_, rest)| rest),
        None => rest,
    });
    let name = rest.trim_start().strip_prefix("mod ")?.trim().strip_suffix(';')?.trim();
    (!name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')).then_some(name)
}

/// `a/b/../c` as `a/c`, and `a/./b` as `a/b`.
fn normal(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The string quoted on a line that begins `key` and then `=`: `path = "tests/all.rs"`, `#[path = "tree.rs"]`.
pub fn quoted_after(line: &str, key: &str) -> Option<String> {
    let rest = line.strip_prefix(key)?.trim_start().strip_prefix('=')?.trim_start().strip_prefix('"')?;
    rest.split('"').next().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::{Compiled, compiled};

    /// A repository with these files, written to a directory of its own under the build's.
    fn repository(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/xtask-compiled").join(name);
        let _ = fs::remove_dir_all(&root);
        for (path, text) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("it is in a directory")).expect("the directory is made");
            fs::write(path, text).expect("written");
        }
        root
    }

    fn paths(compiled: &Compiled) -> Vec<&str> {
        compiled.keys().map(String::as_str).collect()
    }

    #[test]
    fn the_targets_cargo_finds_and_the_modules_each_names_are_compiled_and_nothing_else() {
        let root = repository(
            "found",
            &[
                ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
                ("crates/a/src/lib.rs", "//! A crate.\n\npub mod one;\npub(crate) mod two;\n// mod commented;\n"),
                ("crates/a/src/one.rs", "mod below;\n"),
                ("crates/a/src/one/below.rs", ""),
                ("crates/a/src/two/mod.rs", "mod beside;\n"),
                ("crates/a/src/two/beside.rs", ""),
                ("crates/a/src/commented.rs", ""),
                ("crates/a/src/below.rs", ""),
                ("crates/a/src/bin/tool.rs", ""),
                ("crates/a/benches/bench.rs", ""),
                ("crates/a/examples/example.rs", ""),
                ("crates/a/build.rs", ""),
                ("crates/a/tests/case.rs", "mod helper;\n"),
                ("crates/a/tests/helper.rs", ""),
                ("crates/a/tests/apart/main.rs", ""),
                ("crates/a/tests/data/helper.rs", ""),
                (
                    "fuzz/Cargo.toml",
                    "[package]\nname = \"fuzz\"\n\n[[bin]]\nname = \"any\"\npath = \"targets/any.rs\"\n",
                ),
                ("fuzz/targets/any.rs", ""),
                ("fuzz/targets/other.rs", ""),
            ],
        );
        assert_eq!(
            paths(&compiled(&root)),
            [
                "crates/a/benches/bench.rs",
                "crates/a/build.rs",
                "crates/a/examples/example.rs",
                "crates/a/src/bin/tool.rs",
                "crates/a/src/lib.rs",
                "crates/a/src/one.rs",
                "crates/a/src/one/below.rs",
                "crates/a/src/two/beside.rs",
                "crates/a/src/two/mod.rs",
                "crates/a/tests/apart/main.rs",
                "crates/a/tests/case.rs",
                "crates/a/tests/helper.rs",
                "fuzz/targets/any.rs",
            ]
        );
    }

    #[test]
    fn with_autotests_off_only_what_a_target_names_is_compiled() {
        let all = "#[path = \"cases/one.rs\"]\n// The first.\n\n#[allow(unused)]\nmod one;\nmod two;\nmod block {\n    mod three;\n}\n";
        let root = repository(
            "off",
            &[
                (
                    "crates/c/Cargo.toml",
                    "[package]\nautotests = false # one binary\n\n[[test]]\nname = \"all\"\npath = \"tests/all.rs\"\n",
                ),
                ("crates/c/tests/all.rs", all),
                ("crates/c/tests/cases/one.rs", "mod leaf;\n"),
                ("crates/c/tests/cases/leaf.rs", "#[path = \"one.rs\"]\nmod again;\n"),
                ("crates/c/tests/two.rs", ""),
                ("crates/c/tests/three.rs", ""),
                ("crates/c/tests/left.rs", ""),
            ],
        );
        // A file read at a `#[path]` owns its directory, a `mod` inside a block is not followed, and a file that
        // names itself is read once.
        assert_eq!(
            paths(&compiled(&root)),
            [
                "crates/c/tests/all.rs",
                "crates/c/tests/cases/leaf.rs",
                "crates/c/tests/cases/one.rs",
                "crates/c/tests/two.rs"
            ]
        );
    }

    #[test]
    fn a_module_is_compiled_where_the_cfgs_on_its_way_hold_and_everywhere_if_any_way_is_open() {
        let lib = "#[cfg(unix)]\nmod unix;\n#[cfg(test)]\nmod tested;\n#[cfg(debug_assertions)]\nmod checked;\n#[path = \"shared.rs\"]\nmod two;\n#[cfg(windows)]\n#[path = \"shared.rs\"]\nmod one;\n";
        let root = repository(
            "cfg",
            &[
                ("crates/s/Cargo.toml", "[package]\n"),
                ("crates/s/src/lib.rs", lib),
                ("crates/s/src/unix.rs", "#[cfg(target_os = \"linux\")]\nmod linux;\n"),
                ("crates/s/src/unix/linux.rs", ""),
                ("crates/s/src/tested.rs", ""),
                ("crates/s/src/checked.rs", ""),
                ("crates/s/src/shared.rs", ""),
            ],
        );
        let compiled = compiled(&root);
        let cfgs = |path: &str| compiled.get(path).map(|cfgs| cfgs.join(" "));
        assert_eq!(cfgs("crates/s/src/unix.rs").as_deref(), Some("unix"));
        assert_eq!(cfgs("crates/s/src/unix/linux.rs").as_deref(), Some("unix target_os = \"linux\""));
        assert_eq!(cfgs("crates/s/src/tested.rs").as_deref(), Some(""));
        assert_eq!(cfgs("crates/s/src/checked.rs").as_deref(), Some(""));
        assert_eq!(cfgs("crates/s/src/shared.rs").as_deref(), Some(""));
    }
}
