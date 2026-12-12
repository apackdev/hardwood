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
///
/// The file is read as the compiler reads it, by `lexed`: a comment is not there and a string is one string, so
/// neither can hold a `mod` line, and an attribute goes on to its closing bracket over however many lines.
fn modules(module: &Module, text: &str) -> Vec<Module> {
    let (parent, name) = module.path.rsplit_once('/').unwrap_or(("", &module.path));
    let base = match module.owns {
        true => parent.to_string(),
        false => format!("{parent}/{}", name.strip_suffix(".rs").unwrap_or(name)),
    };
    let (code, strings) = lexed(text);
    let string = |at: &str| at.trim().strip_prefix('"')?.strip_suffix('"')?.parse::<usize>().ok().map(|n| &strings[n]);
    let written = |cfg: &str| written(cfg, &strings);
    let mut modules = Vec::new();
    let mut lines = code.lines().filter(|line| !line.trim().is_empty());
    // What the attributes before a `mod` line say: its `#[path]`, if any, and each `cfg` and `cfg_attr` it is under.
    let (mut at, mut only, mut otherwise): (Option<String>, Vec<String>, Option<(String, String)>) =
        (None, Vec::new(), None);
    while let Some(line) = lines.next() {
        if line.starts_with("#[") || line.starts_with("#![") {
            let attribute = whole(line, &mut lines);
            let Some(inner) = attribute.strip_prefix("#[").and_then(|rest| rest.trim_end().strip_suffix(']')) else {
                (at, only, otherwise) = (None, Vec::new(), None);
                continue;
            };
            let inner = inner.trim();
            if let Some(path) = after_key(inner, "path").and_then(string) {
                at = Some(path.clone());
            } else if let Some(cfg) = called(inner, "cfg") {
                if !checked(cfg) {
                    only.push(written(cfg));
                }
            } else if let Some(args) = called(inner, "cfg_attr") {
                // `cfg_attr(when, what)`: a `path` there reads the module at it where `when` holds and where Rust
                // looks for it elsewhere. A `cfg` there is said as the whole, one the ledger cannot tell of a system;
                // anything else leaves where the module is compiled as it was.
                let (when, what) = args.split_once(',').map_or((args, ""), |(when, what)| (when.trim(), what.trim()));
                match after_key(what, "path").and_then(string) {
                    Some(path) => otherwise = Some((written(when), path.clone())),
                    None if what.contains("cfg(") => only.push(format!("cfg_attr({})", written(args))),
                    None => {}
                }
            }
            continue;
        }
        if let Some(declared) = declared(line) {
            let under = |more: &[String]| {
                let mut cfgs = module.cfgs.clone();
                cfgs.extend(only.iter().chain(more).filter(|cfg| !checked(cfg)).cloned());
                cfgs.dedup();
                cfgs
            };
            let found = |cfgs: Vec<String>| {
                [
                    Module { path: format!("{base}/{declared}.rs"), cfgs: cfgs.clone(), owns: false },
                    Module { path: format!("{base}/{declared}/mod.rs"), cfgs, owns: true },
                ]
            };
            let placed =
                |at: &str, cfgs: Vec<String>| Module { path: normal(&format!("{parent}/{at}")), cfgs, owns: true };
            match (&at, &otherwise) {
                (Some(at), _) => modules.push(placed(&at.replace('\\', "/"), under(&[]))),
                (None, Some((when, at))) => {
                    modules.push(placed(&at.replace('\\', "/"), under(std::slice::from_ref(when))));
                    modules.extend(found(under(&[format!("not({when})")])));
                }
                (None, None) => modules.extend(found(under(&[]))),
            }
        }
        (at, only, otherwise) = (None, Vec::new(), None);
    }
    modules
}

/// The `cfg`s of a file's own inner attributes, `#![cfg(..)]`, each of which must hold for the file to be compiled,
/// read as `modules` reads a module's: over lines, past comments and strings. A `#![cfg_attr(..)]` that applies a
/// `cfg` is said whole, one the ledger cannot tell of a system. One of the checked build is not among them.
pub fn own(text: &str) -> Vec<String> {
    let (code, strings) = lexed(text);
    let mut own = Vec::new();
    let mut lines = code.lines().filter(|line| !line.trim().is_empty());
    while let Some(line) = lines.next() {
        if !line.starts_with("#![") {
            continue;
        }
        let attribute = whole(line, &mut lines);
        let Some(inner) = attribute.strip_prefix("#![").and_then(|rest| rest.trim_end().strip_suffix(']')) else {
            continue;
        };
        let inner = inner.trim();
        if let Some(cfg) = called(inner, "cfg").filter(|cfg| !checked(cfg)) {
            own.push(written(cfg, &strings));
        } else if let Some(args) = called(inner, "cfg_attr").filter(|args| args.contains("cfg(")) {
            own.push(format!("cfg_attr({})", written(args, &strings)));
        }
    }
    own.dedup();
    own
}

/// An attribute that begins on `line`, on to its closing bracket over however many lines come after it.
fn whole<'a>(line: &str, lines: &mut impl Iterator<Item = &'a str>) -> String {
    let mut attribute = line.to_string();
    while depth(&attribute) > 0 {
        let Some(more) = lines.next() else { break };
        attribute.push(' ');
        attribute.push_str(more.trim());
    }
    attribute
}

/// A `cfg` as it was written, each string `lexed` took from it said again.
fn written(cfg: &str, strings: &[String]) -> String {
    let mut parts = cfg.split('"');
    let mut out = parts.next().unwrap_or("").to_string();
    while let (Some(number), Some(rest)) = (parts.next(), parts.next()) {
        let said = number.parse::<usize>().ok().and_then(|n| strings.get(n)).map_or(number, String::as_str);
        out.push_str(&format!("\"{said}\"{rest}"));
    }
    out
}

/// How many brackets of `text` are open at its end.
fn depth(text: &str) -> i32 {
    text.chars()
        .map(|char| match char {
            '[' | '(' | '{' => 1,
            ']' | ')' | '}' => -1,
            _ => 0,
        })
        .sum()
}

/// What `key = ` is given at the start of an attribute's inside: `path = "0"`.
fn after_key<'a>(inner: &'a str, key: &str) -> Option<&'a str> {
    Some(inner.strip_prefix(key)?.trim_start().strip_prefix('=')?.trim())
}

/// What is between the brackets of a call `name(..)` that is the whole of an attribute's inside.
fn called<'a>(inner: &'a str, name: &str) -> Option<&'a str> {
    Some(inner.strip_prefix(name)?.trim_start().strip_prefix('(')?.strip_suffix(')')?.trim())
}

/// A file as the compiler reads it: each comment a space, kept over the lines it takes, and each string, character
/// and byte literal its number in the list of strings returned with it, `"0"`, or for a character a space. What a
/// string says is kept as it is written, its escapes not read.
fn lexed(text: &str) -> (String, Vec<String>) {
    let chars: Vec<char> = text.chars().collect();
    let (mut code, mut strings) = (String::new(), Vec::new());
    let mut at = 0;
    while at < chars.len() {
        let (char, next) = (chars[at], chars.get(at + 1).copied());
        if char == '/' && next == Some('/') {
            while at < chars.len() && chars[at] != '\n' {
                at += 1;
            }
            code.push(' ');
        } else if char == '/' && next == Some('*') {
            let mut depth = 0;
            while at < chars.len() {
                match (chars[at], chars.get(at + 1).copied()) {
                    ('/', Some('*')) => (depth, at) = (depth + 1, at + 2),
                    ('*', Some('/')) => (depth, at) = (depth - 1, at + 2),
                    ('\n', _) => (code.push('\n'), at += 1).1,
                    _ => at += 1,
                }
                if depth == 0 {
                    break;
                }
            }
            code.push(' ');
        } else if let Some((hashes, from)) = string_start(&chars, at) {
            // A string, plain or raw, of bytes or not: from the quote that opens it to the one that closes it.
            let mut end = from;
            loop {
                match chars.get(end) {
                    None => break,
                    Some('\\') if hashes.is_none() => end += 2,
                    Some('"')
                        if chars[end + 1..].iter().take(hashes.unwrap_or(0)).filter(|char| **char == '#').count()
                            == hashes.unwrap_or(0) =>
                    {
                        break;
                    }
                    Some(_) => end += 1,
                }
            }
            let end = end.min(chars.len());
            strings.push(chars[from..end].iter().collect());
            code.push_str(&format!("\"{}\"", strings.len() - 1));
            at = end + 1 + hashes.unwrap_or(0);
        } else if char == '\'' && (next == Some('\\') || chars.get(at + 2) == Some(&'\'')) {
            // A character, not a lifetime: `'x'`, `'\''`, `'\u{1F600}'`.
            at += if next == Some('\\') { 3 } else { 1 };
            while at < chars.len() && chars[at] != '\'' {
                at += 1;
            }
            at += 1;
            code.push(' ');
        } else {
            code.push(char);
            at += 1;
        }
    }
    (code, strings)
}

/// Whether a string literal starts at `at`: `"`, `b"`, `c"`, `r"`, `r#"`, `br##"` and so on. If so, how many `#`
/// a raw one has, none for a plain one, and where what it says starts.
fn string_start(chars: &[char], at: usize) -> Option<(Option<usize>, usize)> {
    let mut i = at;
    if matches!(chars.get(i), Some('b' | 'c')) {
        i += 1;
    }
    if chars.get(i) == Some(&'r') {
        let hashes = chars[i + 1..].iter().take_while(|char| **char == '#').count();
        return (chars.get(i + 1 + hashes) == Some(&'"')).then_some((Some(hashes), i + 2 + hashes));
    }
    (chars.get(i) == Some(&'"')).then_some((None, i + 1))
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

    #[test]
    fn a_module_is_read_as_the_compiler_reads_it_past_comments_strings_and_attributes_over_lines() {
        let lib = r##"#[cfg(all(
    unix,
    target_os = "linux"
))]
mod multi;
/*
mod in_comment;
/* nested */
mod still_comment;
*/
const S: &str = "
mod in_string; \" still
";
const R: &str = r#"
mod in_raw; "
"#;
const B: &[u8] = br"
mod in_bytes;
";
const Q: char = '"';
mod after_char;
const E: char = '\'';
mod after_escape;
const P: [char; 2] = ['\'','"'];
mod after_pair;
const D: &str = "\"";
mod after_escaped_quote;
fn h<'a>() {}
const A: &str = "'";
mod after_single;
fn f<'a>(_: &'a str) {}
mod after_lifetime;
// a "quote in a comment
mod after_quote;
#[cfg_attr(windows, path = "win.rs")]
mod either;
#[cfg_attr(unix, allow(dead_code))]
mod attributed;
#[cfg_attr(unix, cfg(target_os = "linux"))]
mod applied;
"##;
        let mut files = vec![("crates/z/Cargo.toml", "[package]\n"), ("crates/z/src/lib.rs", lib)];
        for name in [
            "multi",
            "in_comment",
            "still_comment",
            "in_string",
            "in_raw",
            "in_bytes",
            "after_char",
            "after_escape",
            "after_pair",
            "after_escaped_quote",
            "after_single",
            "after_lifetime",
            "after_quote",
            "win",
            "either",
            "attributed",
            "applied",
        ] {
            files.push((Box::leak(format!("crates/z/src/{name}.rs").into_boxed_str()), ""));
        }
        let compiled = compiled(&repository("lexed", &files));
        let cfgs: Vec<(&str, String)> = compiled
            .iter()
            .map(|(path, cfgs)| (path.strip_prefix("crates/z/src/").unwrap_or(path), cfgs.join(" ")))
            .collect();
        assert_eq!(
            cfgs,
            [
                ("after_char.rs", String::new()),
                ("after_escape.rs", String::new()),
                ("after_escaped_quote.rs", String::new()),
                ("after_lifetime.rs", String::new()),
                ("after_pair.rs", String::new()),
                ("after_quote.rs", String::new()),
                ("after_single.rs", String::new()),
                ("applied.rs", "cfg_attr(unix, cfg(target_os = \"linux\"))".to_string()),
                ("attributed.rs", String::new()),
                ("either.rs", "not(windows)".to_string()),
                ("lib.rs", String::new()),
                ("multi.rs", "all( unix, target_os = \"linux\" )".to_string()),
                ("win.rs", "windows".to_string()),
            ]
        );
    }
}
