use crate::comments::rust::{Token, TokenKind, tokenize};
use crate::files::{self, Text};
use crate::out;
use crate::report::{self, Outcome};
use crate::toml::{self, Event, Value};
use std::collections::{HashMap, HashSet};
use std::fmt::Arguments;
use std::path::Path;

const LEDGER: &str = "docs/security/unsafe.md";
const SYS: &str = "crates/kestrel-sys";

pub fn run(root: &Path) -> bool {
    report::print("check-unsafe", check(root, |line| out::line(line)))
}

fn read(root: &Path, path: &Path) -> Result<String, String> {
    match files::read(root, path, |_| true) {
        Ok(Text::Read(text)) => Ok(text),
        Ok(_) => Err(format!("{} is not UTF-8", out::path(path))),
        Err(error) => Err(format!("cannot read {}: {error}", out::path(path))),
    }
}

type Rows = HashMap<usize, usize>;
type Functions<'a> = HashMap<&'a str, Rows>;
type Ledger<'a> = HashMap<&'a str, Functions<'a>>;

fn cells(line: &str) -> Option<[&str; 4]> {
    line.trim()
        .strip_prefix('|')?
        .strip_suffix('|')?
        .split('|')
        .map(str::trim)
        .collect::<Vec<_>>()
        .try_into()
        .ok()
}

fn ledger<'a>(text: &'a str, mut report: impl FnMut(usize, &'static str)) -> Ledger<'a> {
    let mut map = Ledger::new();
    let mut lines = text
        .lines()
        .enumerate()
        .skip_while(|(_, line)| !line.contains('|'));
    let Some((header, line)) = lines.next() else {
        report(1, "ledger-form");
        return map;
    };
    if cells(line) != Some(["파일", "함수", "순번", "불변식"]) {
        report(header + 1, "ledger-form");
    }
    if !lines
        .next()
        .and_then(|(_, line)| cells(line))
        .is_some_and(|parts| {
            parts
                .iter()
                .all(|s| s.len() >= 3 && s.bytes().all(|b| b == b'-'))
        })
    {
        report(header + 2, "ledger-form");
    }
    let mut ended = false;
    for (index, line) in lines {
        if line.trim().is_empty() {
            ended = true;
            continue;
        }
        let Some([file, name, number, invariant]) = cells(line).filter(|_| !ended) else {
            report(index + 1, "ledger-form");
            continue;
        };
        let Some(n) = number
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0 && n.to_string() == number)
        else {
            report(index + 1, "ledger-form");
            continue;
        };
        if file.is_empty()
            || name.is_empty()
            || map
                .entry(file)
                .or_default()
                .entry(name)
                .or_default()
                .insert(n, index + 1)
                .is_some()
        {
            report(index + 1, "ledger-form");
        }
        if invariant.is_empty() {
            report(index + 1, "empty-invariant");
        }
    }
    map
}

fn function<'a>(tokens: &[Token<'a>]) -> Option<&'a str> {
    let tokens = match tokens {
        [keyword, abi, rest @ ..] if keyword.text == "extern" && abi.kind == TokenKind::Literal => {
            rest
        }
        [keyword, rest @ ..] if keyword.text == "extern" => rest,
        _ => tokens,
    };
    match tokens {
        [keyword, name, ..] if keyword.text == "fn" && name.kind == TokenKind::Ident => {
            Some(name.text)
        }
        _ => None,
    }
}

#[derive(Default)]
struct Scope {
    owner: usize,
    signature: Option<usize>,
    attribute: bool,
}

fn scan(
    src: &str,
    mut listed: Option<&mut Functions>,
    mut report: impl FnMut(usize, usize, &str),
) -> Vec<usize> {
    let mut tokens = tokenize(src);
    tokens.retain(|t| !t.is_comment());
    let mut names = HashMap::from([("-", 0)]);
    let mut slots = vec![(
        0,
        listed
            .as_mut()
            .and_then(|m| m.remove("-"))
            .unwrap_or_default(),
    )];
    let mut stack = Vec::new();
    let mut scope = Scope::default();
    let mut previous = ("", "");
    for (i, t) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1).map(|t| t.text);
        let name = t.text.strip_prefix("r#").unwrap_or(t.text);
        let extra_site = match name {
            "global_asm" => true,
            "no_mangle" | "export_name" | "link_section" => previous != ("unsafe", "("),
            _ => false,
        };
        if extra_site {
            let slot = scope.signature.unwrap_or(scope.owner);
            count_site(&mut slots, listed.is_some(), slot, t, &mut report);
        }
        match (name, next) {
            ("include", _) => report(t.line, t.column, "include-macro"),
            ("#", Some("[")) => (),
            ("#", Some("!")) if tokens.get(i + 2).is_some_and(|t| t.text == "[") => (),
            ("#", _) => report(t.line, t.column, "macro-attribute"),
            ("$", _) if scope.attribute => report(t.line, t.column, "macro-attribute"),
            ("path", Some("=")) if scope.attribute => report(t.line, t.column, "path-attribute"),
            _ => (),
        }
        match t.text {
            "fn" | "unsafe" => {
                let start = i + usize::from(t.text == "unsafe");
                let declared = tokens.get(start..).and_then(function).map(|name| {
                    *names.entry(name).or_insert_with(|| {
                        let id = slots.len();
                        slots.push((
                            0,
                            listed
                                .as_mut()
                                .and_then(|m| m.remove(name))
                                .unwrap_or_default(),
                        ));
                        id
                    })
                });
                if t.text == "fn" {
                    if declared.is_some() {
                        scope.signature = declared;
                    }
                } else {
                    let slot = declared.or(scope.signature).unwrap_or(scope.owner);
                    count_site(&mut slots, listed.is_some(), slot, t, &mut report);
                }
            }
            "{" | "(" | "[" => {
                let attribute =
                    scope.attribute || (t.text == "[" && matches!(previous, (_, "#") | ("#", "!")));
                let owner = if t.text == "{" {
                    scope.signature.take()
                } else {
                    scope.signature
                }
                .unwrap_or(scope.owner);
                stack.push(scope);
                scope = Scope {
                    owner,
                    signature: None,
                    attribute,
                };
            }
            "}" | ")" | "]" => scope = stack.pop().unwrap_or_default(),
            ";" => scope.signature = None,
            _ => (),
        }
        previous = (previous.1, t.text);
    }
    slots
        .into_iter()
        .flat_map(|(_, rows)| rows.into_values())
        .collect()
}

fn count_site(
    slots: &mut [(usize, Rows)],
    listed: bool,
    slot: usize,
    token: &Token,
    report: &mut impl FnMut(usize, usize, &str),
) {
    if !listed {
        report(token.line, token.column, "outside-sys");
    } else if let Some((count, rows)) = slots.get_mut(slot) {
        *count += 1;
        if rows.remove(count).is_none() {
            report(token.line, token.column, "unlisted");
        }
    }
}

fn target_path(path: &[String]) -> bool {
    matches!(path, [target, key] if key == "path" && matches!(target.as_str(), "lib" | "bin" | "example" | "test" | "bench"))
}

fn inherits(events: &[Event]) -> bool {
    let mut inherited = false;
    for event in events {
        match event {
            Event::Header {
                array: true, path, ..
            } if path.first().is_some_and(|s| s == "lints") => return false,
            Event::Key { path, value, .. } if path == &["lints", "workspace"] => {
                if inherited || !matches!(value, Value::Word(v) if v == "true") {
                    return false;
                }
                inherited = true;
            }
            _ => (),
        }
    }
    inherited
}

fn check(root: &Path, mut emit: impl FnMut(Arguments)) -> Result<Outcome, String> {
    let root = root
        .canonicalize()
        .map_err(|e| format!("cannot resolve root: {e}"))?;
    let entries = files::list(&root).map_err(|e| format!("cannot list files: {e}"))?;
    let paths: HashSet<_> = entries
        .iter()
        .filter(|e| !e.link)
        .map(|e| e.path.as_path())
        .collect();
    let text = read(&root, Path::new(LEDGER))?;
    let mut issues = Vec::new();
    let mut map = ledger(&text, |line, kind| issues.push((line, kind)));
    let mut outcome = Outcome {
        checked: 1,
        violations: 0,
    };
    for entry in entries.iter().filter(|e| !e.link) {
        let path = &entry.path;
        let filename = files::folded(
            path.file_name()
                .and_then(|n| n.to_str())
                .ok_or("invalid filename")?,
        );
        let shown = out::path(path);
        if filename == "cargo.toml" {
            let src = read(&root, path)?;
            let events = toml::events(&src).ok_or_else(|| format!("{shown}: invalid TOML"))?;
            let mut package = false;
            for event in &events {
                match event {
                    Event::Key {
                        path, value, line, ..
                    } if target_path(path)
                        && !matches!(value, Value::Text(file) if files::folded(file).ends_with(".rs")) =>
                    {
                        outcome.violations += 1;
                        emit(format_args!("{shown}:{line}:1: target-path"));
                    }
                    Event::Header { path, .. } | Event::Key { path, .. }
                        if path
                            .first()
                            .is_some_and(|s| matches!(s.as_str(), "package" | "project")) =>
                    {
                        package = true
                    }
                    Event::Item {
                        path: key,
                        value: Value::Text(member),
                        line,
                    } if key == &["workspace", "members"]
                        && path == Path::new("Cargo.toml")
                        && !paths.contains(Path::new(member).join("Cargo.toml").as_path()) =>
                    {
                        return Err(format!("{shown}:{line}:1: missing-member-manifest"));
                    }
                    _ => (),
                }
            }
            if path.parent() != Some(Path::new(SYS))
                && (package || path != Path::new("Cargo.toml"))
                && !inherits(&events)
            {
                outcome.violations += 1;
                emit(format_args!("{shown}:1:1: lints-not-inherited"));
            }
        } else if filename.ends_with(".rs") {
            let src = read(&root, path)?;
            let mut rows = Functions::new();
            let listed = if path.starts_with(SYS) {
                Some(
                    map.get_mut(path.to_str().ok_or("invalid path")?)
                        .unwrap_or(&mut rows),
                )
            } else {
                None
            };
            let stale = scan(&src, listed, |line, column, kind| {
                outcome.violations += 1;
                emit(format_args!("{shown}:{line}:{column}: {kind}"));
            });
            issues.extend(stale.into_iter().map(|line| (line, "stale")));
        } else {
            continue;
        }
        outcome.checked += 1;
    }
    for functions in map.into_values() {
        for rows in functions.into_values() {
            for line in rows.into_values() {
                issues.push((line, "stale"));
            }
        }
    }
    issues.sort_unstable();
    outcome.violations += issues.len();
    for (line, kind) in issues {
        emit(format_args!("{LEDGER}:{line}:1: {kind}"));
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comments::{Finding, Kind, rust::comments};
    use std::fs;

    const HEADER: &str = "| 파일 | 함수 | 순번 | 불변식 |\n|---|---|---|---|\n";
    const FILE: &str = "crates/kestrel-sys/src/lib.rs";

    fn findings(path: &str, src: &str, rows: &str) -> Vec<String> {
        fixture(&format!("{HEADER}{rows}"), &[(path, src)]).unwrap()
    }

    fn fixture(table: &str, files: &[(&str, &str)]) -> Result<Vec<String>, String> {
        let root = std::env::temp_dir().join(format!(
            "unsafe-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        for (name, text) in [(LEDGER, table)].into_iter().chain(files.iter().copied()) {
            let file = root.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let mut lines = Vec::new();
        let result = check(&root, |line| lines.push(line.to_string()));
        fs::remove_dir_all(root).unwrap();
        assert_eq!(result?.violations, lines.len());
        Ok(lines)
    }

    #[test]
    fn checks_nested_target() {
        assert_eq!(
            findings("x/target/lib.rs", "unsafe fn f() {}", ""),
            ["x/target/lib.rs:1:1: outside-sys"]
        );
    }

    #[test]
    fn outside_sites_leave_rows_stale() {
        assert_eq!(
            findings("app/lib.rs", "unsafe fn f(){}", "|app/lib.rs|f|1|X|"),
            [
                "app/lib.rs:1:1: outside-sys",
                "docs/security/unsafe.md:3:1: stale"
            ]
        );
    }

    #[test]
    fn exact_owner_and_ordinal_required() {
        for (src, row) in [
            ("unsafe fn r#type(){}", "type|1"),
            ("unsafe extern \"C\" fn f(){}", "absent|1"),
            ("fn outer(){\nunsafe fn inner(){} }", "outer|1"),
            ("unsafe fn f(){}", "f|2"),
        ] {
            let line = src.lines().count();
            assert_eq!(
                findings(FILE, src, &format!("|{FILE}|{row}|X|")),
                [
                    format!("{FILE}:{line}:1: unlisted"),
                    format!("{LEDGER}:3:1: stale")
                ]
            );
        }
    }

    #[test]
    fn raw_names_share_ordinals_per_file() {
        let other = "crates/kestrel-sys/src/other.rs";
        let src = "unsafe fn r#type(){}\nmod m { unsafe fn r#type(){} }";
        let files = [(FILE, src), (other, "unsafe fn r#type(){}")];
        let table = format!("{HEADER}|{FILE}|r#type|1|X|\n|{other}|r#type|1|Y|");
        assert_eq!(
            fixture(&table, &files).unwrap(),
            [format!("{FILE}:2:9: unlisted")]
        );
        let complete = format!("{table}\n|{FILE}|r#type|2|Z|");
        assert!(fixture(&complete, &files).unwrap().is_empty());
    }

    #[test]
    fn first_table_and_blank_lines() {
        let row = format!("|{FILE}|f|1|X|");
        let table = format!("# 대장\n\n{}{}\n\n  \n", HEADER.replace("---", "----"), row);
        assert!(
            fixture(&table, &[(FILE, "unsafe fn f(){}")])
                .unwrap()
                .is_empty()
        );
        for (table, line) in [
            ("머리말".to_owned(), 1),
            (format!("머리말\na|b\n{HEADER}"), 2),
            (HEADER.replace("함수", "이름"), 1),
            (HEADER.lines().next().unwrap().to_owned(), 2),
            (HEADER.replacen("---", "--", 1), 2),
            (HEADER.replacen("---", ":-:", 1), 2),
            (format!("{HEADER}{row}\n\n|{FILE}|f|2|Y|"), 5),
        ] {
            let mut issues = Vec::new();
            ledger(&table, |n, kind| issues.push((n, kind)));
            assert!(issues.contains(&(line, "ledger-form")), "{table}");
        }
    }

    #[test]
    fn row_edges_names_and_numbers() {
        for row in ["x|y|1|z|", "|x|y|1|z", "| |y|1|z|", "|x| |1|z|"]
            .map(str::to_owned)
            .into_iter()
            .chain(
                ["01", "+1", "-1", "a", "", "18446744073709551616"].map(|n| format!("|x|y|{n}|z|")),
            )
        {
            assert_eq!(
                findings(FILE, "", &row),
                [format!("{LEDGER}:3:1: ledger-form")],
                "{row}"
            );
        }
    }

    #[test]
    fn lint_scope_and_unique_key() {
        for (path, src) in [
            ("Cargo.toml", "[project]"),
            ("crates/kestrel-sys/sub/Cargo.toml", "[package]"),
            ("app/Cargo.toml", "[[lints]]\nworkspace=true"),
            ("app/Cargo.toml", "[lints]\nworkspace=true\nworkspace=true"),
        ] {
            assert_eq!(
                findings(path, src, ""),
                [format!("{path}:1:1: lints-not-inherited")]
            );
        }
    }

    #[test]
    fn explicit_member_manifest() {
        let root = ("Cargo.toml", "[workspace]\nmembers=['app']");
        assert_eq!(
            fixture(HEADER, &[root]).unwrap_err(),
            "Cargo.toml:2:1: missing-member-manifest"
        );
        let member = (
            "app/Cargo.toml",
            "lints.workspace=true\n[package]\nname='app'",
        );
        assert!(fixture(HEADER, &[root, member]).unwrap().is_empty());
    }

    fn check_lexer(prefix: &str, line: usize, mut expected: Vec<Finding>) {
        let src = &format!("{prefix}\npub unsafe fn f() {{}}\n");
        assert_eq!(
            findings("app/lib.rs", src, ""),
            [format!("app/lib.rs:{line}:5: outside-sys")]
        );
        assert_eq!(comments(src), expected);
        expected.push(Finding {
            line: line + 1,
            column: 1,
            kind: Kind::RustLineComment,
        });
        assert_eq!(comments(&format!("{src}// end")), expected);
    }

    #[test]
    fn shebangs_do_not_hide_following_unsafe_or_comments() {
        for first_line in ["#!/*", "#!\"", "\u{feff}#!/bin/sh r#\""] {
            check_lexer(
                first_line,
                2,
                vec![Finding {
                    line: 1,
                    column: 1,
                    kind: Kind::RustShebang,
                }],
            );
        }
    }

    #[test]
    fn macro_arguments_do_not_hide_following_unsafe_or_comments() {
        const DEFINITION: &str = "macro_rules! m { ($($t:tt)*) => {}; }";
        for argument in [
            "\"\"b'a",
            "\"\"r\"\\\"\"",
            "'a'b'x",
            "r#\"\"#b'a",
            "'r#r\"\\\"\"",
            "r#a\u{301}b'a",
            "'a\u{301}r\"\\\"\"",
            "0α\u{301}b'x",
        ] {
            check_lexer(&format!("{DEFINITION}\nm!({argument});"), 3, vec![]);
        }
    }

    #[test]
    fn outside_sys_only_counts_keywords() {
        let src = r###"// unsafe
/* unsafe */ "unsafe" r#"unsafe"# 'u' 'unsafe r#unsafe unsafe_code"###;
        assert!(findings("app/lib.rs", src, "").is_empty());
        assert_eq!(
            findings("crates/kestrel-sys2/lib.rs", "  unsafe {}", ""),
            ["crates/kestrel-sys2/lib.rs:1:3: outside-sys"]
        );
    }

    #[test]
    fn nested_functions_restore_outer_ordinal() {
        let src = "unsafe impl T for X { fn outer(){ unsafe {} unsafe fn inner(){unsafe {}} unsafe {} } }";
        let rows = format!(
            "|{FILE}|-|1|A|\n|{FILE}|outer|1|B|\n|{FILE}|inner|1|C|\n|{FILE}|inner|2|D|\n|{FILE}|outer|2|E|"
        );
        assert!(findings(FILE, src, &rows).is_empty());
        assert_eq!(
            findings(FILE, "unsafe fn f() {}", ""),
            [format!("{FILE}:1:1: unlisted")]
        );
    }

    #[test]
    fn global_asm_counts_as_unsafe() {
        let src = "use core::arch::global_asm;\nglobal_asm!(\"\");\ncore::arch::global_asm!(\"\");";
        assert_eq!(
            findings("app/asm.rs", src, ""),
            [
                "app/asm.rs:1:17: outside-sys",
                "app/asm.rs:2:1: outside-sys",
                "app/asm.rs:3:13: outside-sys"
            ]
        );
        let rows = format!("|{FILE}|-|1|A|\n|{FILE}|f|1|B|");
        let sys = "global_asm!(\"\");\nfn f() { global_asm!(\"\"); }";
        assert!(findings(FILE, sys, &rows).is_empty());
        assert_eq!(
            findings(FILE, "global_asm!(\"\");", ""),
            [format!("{FILE}:1:1: unlisted")]
        );
    }

    #[test]
    fn unsafe_names_count_once_with_or_without_wrapper() {
        let row = format!("|{FILE}|-|1|A|");
        for prefix in ["", "r#"] {
            for attr in ["no_mangle", "export_name=\"x\"", "link_section=\"x\""] {
                let bare = format!("#[{prefix}{attr}]");
                assert_eq!(findings(FILE, &bare, ""), [format!("{FILE}:1:3: unlisted")]);
                assert!(findings(FILE, &bare, &row).is_empty());
                let wrapped = format!("#[unsafe({prefix}{attr})]");
                assert_eq!(
                    findings("app/lib.rs", &wrapped, ""),
                    ["app/lib.rs:1:3: outside-sys"]
                );
                assert!(findings(FILE, &wrapped, &row).is_empty());
            }
        }
        let src = "fn f(){r#global_asm!(\"\");}";
        assert_eq!(findings(FILE, src, ""), [format!("{FILE}:1:8: unlisted")]);
        assert!(findings(FILE, src, &format!("|{FILE}|f|1|A|")).is_empty());
    }

    #[test]
    fn imports_and_macro_arguments_keep_original_names() {
        for prefix in ["", "r#"] {
            let asm = format!("use core::arch::{prefix}global_asm as ga; ga!(\"\");");
            assert_eq!(findings(FILE, &asm, ""), [format!("{FILE}:1:17: unlisted")]);
            let src = format!(
                r#"use core::{prefix}include as inc; inc!("x.txt");
macro_rules! m {{ ($i:ident) => {{ $i!("x.txt"); }} }}
m!({prefix}include);
let {prefix}include = 1;"#
            );
            assert_eq!(
                findings(FILE, &src, ""),
                [
                    format!("{FILE}:1:11: include-macro"),
                    format!("{FILE}:3:4: include-macro"),
                    format!("{FILE}:4:5: include-macro"),
                ]
            );
        }
    }

    #[test]
    fn detached_hashes_cannot_assemble_attributes() {
        let src = r#"macro_rules! a { ($b:tt) => {
# $b mod x; } }
a!([path = "x.txt"]);
macro_rules! c { ($h:tt , $b:tt) => { $h $b mod x; } }
c!(#, [path = "x.txt"]);
# !$b"#;
        for file in [FILE, "app/lib.rs"] {
            assert_eq!(
                findings(file, src, ""),
                [
                    format!("{file}:2:1: macro-attribute"),
                    format!("{file}:5:4: macro-attribute"),
                    format!("{file}:6:1: macro-attribute"),
                ]
            );
            let allowed = r##"#![allow(x)] #[derive(Debug)] struct S; let r#type = r#"…"#;"##;
            assert!(findings(file, allowed, "").is_empty());
        }
    }

    #[test]
    fn attribute_metavariables_reject_path_and_attribute_forwarding() {
        for file in [FILE, "app/lib.rs"] {
            let src = r#"macro_rules! a { ($m:meta) => {
#[$m] mod x; } }
a!(path = "x.txt");
$(#[$m:meta])*
#![cfg_attr(unix, path = $x)]"#;
            assert_eq!(
                findings(file, src, ""),
                [
                    format!("{file}:2:3: macro-attribute"),
                    format!("{file}:4:5: macro-attribute"),
                    format!("{file}:5:19: path-attribute"),
                    format!("{file}:5:26: macro-attribute"),
                ]
            );
            let allowed = "macro_rules! id { ($x:expr) => { #[allow(unused)] let y = $x; } }";
            assert!(findings(file, allowed, "").is_empty());
        }
    }

    #[test]
    fn source_inclusion_is_forbidden_across_crates() {
        for file in [FILE, "app/lib.rs"] {
            for prefix in ["", "r#"] {
                let src = format!(
                    "{prefix}include!(\"a.txt\");\n#[{prefix}path=\"a.rs\"] mod a;\n#![cfg_attr(unix, {prefix}path=\"b.txt\")]"
                );
                assert_eq!(
                    findings(file, &src, ""),
                    [
                        format!("{file}:1:1: include-macro"),
                        format!("{file}:2:3: path-attribute"),
                        format!("{file}:3:19: path-attribute"),
                    ]
                );
            }
            let allowed = r#"#[cfg_attr(unix, test)] fn f(){let path = 1; include_str!("x"); include_bytes!("x");}"#;
            assert!(findings(file, allowed, "").is_empty());
        }
    }

    #[test]
    fn only_rust_target_paths_are_allowed() {
        for (src, line) in [
            ("[lib]\npath='a.txt'", 2),
            ("[[bin]]\npath='a.txt'", 2),
            ("example.path='a.txt'", 1),
            ("test={path='a.txt'}", 1),
            ("bench=[{path='ok.rs'},{path='a.txt'}]", 1),
        ] {
            for file in [
                "Cargo.toml",
                "crates/kestrel-sys/Cargo.toml",
                "app/Cargo.toml",
            ] {
                let manifest = format!("lints.workspace=true\n{src}");
                assert_eq!(
                    findings(file, &manifest, ""),
                    [format!("{file}:{}:1: target-path", line + 1)]
                );
                assert!(findings(file, &manifest.replace("a.txt", "a.Rs"), "").is_empty());
            }
        }
        assert!(findings("Cargo.toml", "dependencies.a.path='a'", "").is_empty());
    }

    #[test]
    fn stale_and_blank_are_independent() {
        let rows = format!("|{FILE}|f|1|  |\n|{FILE}|f|3|X|\n|missing.rs|-|1|Y|");
        assert_eq!(
            findings(FILE, "unsafe fn f(){}", &rows),
            [
                format!("{LEDGER}:3:1: empty-invariant"),
                format!("{LEDGER}:4:1: stale"),
                format!("{LEDGER}:5:1: stale")
            ]
        );
        assert!(
            findings(
                FILE,
                "unsafe extern \"C\" fn f(){}",
                &format!("|{FILE}|f|1|X|")
            )
            .is_empty()
        );
    }

    #[test]
    fn requires_boolean_lint_inheritance() {
        for src in [
            "[lints]\nworkspace=true",
            "lints.workspace=true",
            "lints={workspace=true}",
        ] {
            assert!(findings("app/Cargo.toml", src, "").is_empty());
        }
        for src in [
            "[lints]\nworkspace=false",
            "lints.workspace='true'",
            "[package.metadata.lints]\nworkspace=true",
        ] {
            assert_eq!(
                findings("app/Cargo.toml", src, ""),
                ["app/Cargo.toml:1:1: lints-not-inherited"]
            );
        }
        assert!(findings("crates/kestrel-sys/Cargo.toml", "[package]", "").is_empty());
        assert!(findings("Cargo.toml", "[workspace]", "").is_empty());
        assert_eq!(findings("Cargo.toml", "[package]", "").len(), 1);
    }

    #[test]
    fn required_inputs_fail_closed() {
        let root = std::env::temp_dir().join(format!("unsafe-inputs-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("docs")).unwrap();
        fs::create_dir(root.join("docs/security")).unwrap();
        assert!(check(&root, |_| {}).is_err());
        fs::write(root.join(LEDGER), [0xff]).unwrap();
        assert_eq!(
            check(&root, |_| {}).err(),
            Some(format!("{LEDGER} is not UTF-8"))
        );
        fs::write(root.join(LEDGER), HEADER).unwrap();
        fs::write(root.join("lib.rs"), [0xff]).unwrap();
        assert_eq!(
            check(&root, |_| {}).err().as_deref(),
            Some("lib.rs is not UTF-8")
        );
        fs::remove_file(root.join("lib.rs")).unwrap();
        for bad in [b"[broken".as_slice(), b"\xff"] {
            fs::write(root.join("Cargo.toml"), bad).unwrap();
            assert!(check(&root, |_| {}).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_and_duplicate_rows_fail() {
        for row in ["broken", "|x|y|0|z|", "|x|y|1|z|\n|x|y|1|z|", "|x|y|1|"] {
            assert!(
                findings(FILE, "", row)
                    .iter()
                    .any(|s| s.ends_with("ledger-form"))
            );
        }
    }

    #[test]
    fn only_separate_unsafe_identifiers_are_counted() {
        for src in ["'r#unsafe", "x\u{a0}unsafe", "1unsafe"] {
            assert!(findings("app/lib.rs", src, "").is_empty());
        }
        assert_eq!(
            findings("app/lib.rs", "x\u{2028}unsafe", ""),
            ["app/lib.rs:1:3: outside-sys"]
        );
    }
}
