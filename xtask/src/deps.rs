use crate::files::{self, Text};
use crate::out;
use crate::report::{self, Outcome};
use crate::toml::{self, Event, Value};
use std::collections::HashSet;
use std::fmt::Arguments;
use std::path::{Component, Path};

const BUILD_DEPENDENCIES: &[&str] = &["build-dependencies", "build_dependencies"];

pub fn run(root: &Path) -> bool {
    report::print("check-deps", check(root, |line| out::line(line)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Lock,
    Manifest,
    Config,
    BuildScript,
    Toolchain,
}

fn role(path: &Path) -> Option<Role> {
    let in_cargo_dir = path
        .parent()
        .and_then(Path::file_name)
        .and_then(|dir| dir.to_str())
        .is_some_and(|dir| files::folded(dir) == ".cargo");
    match files::folded(path.file_name()?.to_str()?).as_str() {
        "cargo.lock" => Some(Role::Lock),
        "cargo.toml" => Some(Role::Manifest),
        "config" | "config.toml" if in_cargo_dir => Some(Role::Config),
        "rust-toolchain" | "rust-toolchain.toml" => Some(Role::Toolchain),
        "build.rs" => Some(Role::BuildScript),
        _ => None,
    }
}

fn check(root: &Path, mut emit: impl FnMut(Arguments)) -> Result<Outcome, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve root: {error}"))?;
    let entries = files::list(&root).map_err(|error| format!("cannot list files: {error}"))?;
    let manifests: HashSet<_> = entries
        .iter()
        .filter(|entry| matches!(role(&entry.path), Some(Role::Manifest)))
        .filter_map(|entry| entry.path.parent())
        .collect();
    let mut outcome = Outcome::default();
    for entry in &entries {
        let found = if entry.link {
            vec![(1, "link")]
        } else {
            match role(&entry.path) {
                None => continue,
                Some(Role::Toolchain) => vec![(1, "toolchain-file")],
                Some(Role::BuildScript)
                    if entry
                        .path
                        .parent()
                        .is_some_and(|dir| manifests.contains(dir)) =>
                {
                    vec![(1, "build-script")]
                }
                Some(Role::BuildScript) => continue,
                Some(role) => {
                    let text = match files::read(&root, &entry.path, |_| true) {
                        Ok(Text::Read(text)) => text,
                        Ok(Text::NotUtf8 | Text::Unwanted) => {
                            return Err(format!("{} is not UTF-8", out::path(&entry.path)));
                        }
                        Err(error) => {
                            return Err(format!("cannot read {}: {error}", out::path(&entry.path)));
                        }
                    };
                    match toml::events(&text) {
                        None => vec![(1, "toml-form")],
                        Some(events) => match role {
                            Role::Lock => lock_findings(&events),
                            Role::Config => config_findings(&events),
                            _ => manifest_findings(
                                entry.path.parent().unwrap_or(Path::new("")),
                                &events,
                            ),
                        },
                    }
                }
            }
        };
        outcome.checked += 1;
        outcome.violations += found.len();
        let shown = out::path(&entry.path);
        for (line, kind) in found {
            emit(format_args!("{shown}:{line}:1: {kind}"));
        }
    }
    Ok(outcome)
}

fn names(path: &[String]) -> Vec<&str> {
    path.iter().map(String::as_str).collect()
}

fn lock_findings(events: &[Event]) -> Vec<(usize, &'static str)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Key { path, line, .. } if path.last().is_some_and(|key| key == "source") => {
                Some((*line, "lock-source"))
            }
            _ => None,
        })
        .collect()
}

fn config_findings(events: &[Event]) -> Vec<(usize, &'static str)> {
    let mut found: Vec<(usize, &'static str)> = events
        .iter()
        .filter_map(|event| match event {
            Event::Header { path, line, .. } | Event::Key { path, line, .. }
                if path.first().is_none_or(|first| first != "alias") =>
            {
                Some((*line, "cargo-config"))
            }
            Event::Header {
                path, array: false, ..
            }
            | Event::Key {
                path,
                value: Value::Table,
                ..
            } if path.len() == 1 => None,
            Event::Key {
                path,
                value: Value::Text(command),
                ..
            } if names(path) == ["alias", "xtask"]
                && command == "run --package xtask --locked --" =>
            {
                None
            }
            Event::Header { line, .. } | Event::Key { line, .. } => Some((*line, "cargo-alias")),
            Event::Item { .. } => None,
        })
        .collect();
    found.dedup();
    found
}

fn manifest_findings(dir: &Path, events: &[Event]) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    for event in events {
        match event {
            Event::Header { path, line, .. } => {
                let path = names(path);
                if path.iter().any(|part| BUILD_DEPENDENCIES.contains(part)) {
                    found.push((*line, "build-dependencies"));
                }
                if matches!(path.first(), Some(&("patch" | "replace"))) {
                    found.push((*line, "patch"));
                }
            }
            Event::Key {
                path,
                table,
                value,
                line,
            } => {
                let full = names(path);
                let key = full.get(*table..).unwrap_or(&[]);
                if key.iter().any(|part| BUILD_DEPENDENCIES.contains(part)) {
                    found.push((*line, "build-dependencies"));
                }
                if *table == 0 && matches!(full.first(), Some(&("patch" | "replace"))) {
                    found.push((*line, "patch"));
                }
                let build_off = full.len() == 2 && *value == Value::Word("false".to_string());
                if matches!(full.as_slice(), ["package" | "project", "build", ..]) && !build_off {
                    found.push((*line, "build-script"));
                }
                if matches!(
                    full.as_slice(),
                    [
                        "lib" | "bin" | "example" | "test" | "bench",
                        "proc-macro" | "proc_macro"
                    ]
                ) && *value == Value::Word("true".to_string())
                {
                    found.push((*line, "proc-macro"));
                }
                if let Value::Text(text) = value
                    && (full.last() == Some(&"path")
                        || matches!(full.as_slice(), ["package" | "project", "workspace"]))
                    && escapes(dir, text)
                {
                    found.push((*line, "outside-path"));
                }
            }
            Event::Item { path, value, line } => {
                let full = names(path);
                if matches!(
                    full.as_slice(),
                    [
                        "lib" | "bin" | "example" | "test" | "bench",
                        "crate-type" | "crate_type"
                    ]
                ) && *value == Value::Text("proc-macro".to_string())
                {
                    found.push((*line, "proc-macro"));
                }
                if let Value::Text(text) = value
                    && matches!(
                        full.as_slice(),
                        ["workspace", "members" | "default-members"]
                            | ["project", "workspace", "members" | "default-members"]
                    )
                {
                    if text.contains(['*', '?', '[', ']', '{', '}', '!']) {
                        found.push((*line, "member-glob"));
                    } else if escapes(dir, text) {
                        found.push((*line, "outside-path"));
                    }
                }
            }
        }
    }
    found.dedup();
    found
}

fn escapes(dir: &Path, text: &str) -> bool {
    let mut parts: Vec<_> = dir.components().collect();
    for component in Path::new(text).components() {
        match component {
            Component::Normal(_) => parts.push(component),
            Component::CurDir => {}
            Component::ParentDir => match parts.pop() {
                Some(_) => {}
                None => return true,
            },
            Component::RootDir | Component::Prefix(_) => return true,
        }
    }
    parts.iter().enumerate().any(|(index, part)| {
        part.as_os_str().to_str().is_some_and(|name| {
            let folded = files::folded(name);
            folded == ".git" || (index == 0 && files::tool_folder(&folded))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{check, config_findings, escapes, lock_findings, manifest_findings};
    use crate::toml;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    fn events(src: &str) -> Vec<toml::Event> {
        toml::events(src).unwrap()
    }

    fn manifest(src: &str) -> Vec<(usize, &'static str)> {
        manifest_findings(Path::new("crates/m"), &events(src))
    }

    #[test]
    fn initial_bom_preserves_first_header() {
        assert_eq!(
            manifest("\u{feff}[lib]\nproc_macro=true"),
            [(2, "proc-macro")]
        );
    }

    #[test]
    fn lock_sources_are_found() {
        let lock = "version = 4\n\n[[package]]\nname = \"a\"\nversion = \"0.0.0\"\n\n[[package]]\nname = \"b\"\nsource = \"registry+https://example.invalid/index\"\n";
        assert_eq!(lock_findings(&events(lock)), [(9, "lock-source")]);
        assert!(lock_findings(&events("version = 4\n[[package]]\nname = \"a\"\n")).is_empty());
    }

    #[test]
    fn build_time_code_is_found() {
        let src = concat!(
            "[package]\n",
            "name = \"x\"\n",
            "build = \"gen.rs\"\n",
            "[lib]\n",
            "proc-macro = true\n",
            "crate-type = [\"proc-macro\"]\n",
            "[build-dependencies]\n",
            "tool = { path = \"../tool\" }\n",
            "[target.'cfg(unix)'.build-dependencies]\n",
            "[dependencies]\n",
            "x = { path = \"../x\" }\n",
            "build_dependencies.y = { path = \"y\" }\n",
        );
        assert_eq!(
            manifest(src),
            [
                (3, "build-script"),
                (5, "proc-macro"),
                (6, "proc-macro"),
                (7, "build-dependencies"),
                (9, "build-dependencies"),
                (12, "build-dependencies"),
            ]
        );
    }

    #[test]
    fn spellings_that_hide_keys_are_found() {
        let src = concat!(
            "package = { name = \"x\", build = true }\n",
            "\"lib\".\"proc_macro\" = true\n",
            "patch.crates-io.a = { path = \"a\" }\n",
            "[\"build\\u002ddependencies\"]\n",
            "[replace]\n",
            "description = \"\"\"\n[patch.fake]\n\"\"\"\n",
        );
        assert_eq!(
            manifest(src),
            [
                (1, "build-script"),
                (2, "proc-macro"),
                (3, "patch"),
                (4, "build-dependencies"),
                (5, "patch"),
            ]
        );
    }

    #[test]
    fn paths_must_stay_inside_the_repository() {
        let src = concat!(
            "[workspace]\n",
            "members = [\"app\", \"../../../outside\"]\n",
            "[dependencies]\n",
            "near = { path = \"../sibling\" }\n",
            "far = { path = \"../../../elsewhere\" }\n",
            "abs = { path = \"/opt/crate\" }\n",
            "[[bin]]\n",
            "path = \"../../../main.rs\"\n",
            "[package]\n",
            "workspace = \"../../..\"\n",
        );
        assert_eq!(
            manifest(src),
            [
                (2, "outside-path"),
                (5, "outside-path"),
                (6, "outside-path"),
                (8, "outside-path"),
                (10, "outside-path"),
            ]
        );
        assert!(!escapes(Path::new(""), "app/./x/../y"));
        assert!(escapes(Path::new("a"), "b/../../.."));
    }

    #[test]
    fn ordinary_manifests_pass() {
        let workspace = "[workspace]\nmembers = [\n    \"app\",\n    \"xtask\",\n]\nresolver = \"3\"\n\n[workspace.lints.clippy]\nunwrap_used = \"deny\"\n";
        assert!(manifest_findings(Path::new(""), &events(workspace)).is_empty());
        let member = "[package]\nname = \"m\"\nbuild = false\n[lib]\nproc-macro = false\n[dependencies]\nkestrel-base = { path = \"../base\" }\n[lints]\nworkspace = true\n";
        assert!(manifest(member).is_empty());
    }

    #[test]
    fn cargo_config_holds_only_aliases() {
        let ok = "[alias]\nxtask = \"run --package xtask --locked --\"\n";
        assert!(config_findings(&events(ok)).is_empty());
        let bad =
            "[alias]\nx = \"y\"\n[build]\nrustc-wrapper = \"/tmp/w\"\ntarget.x.runner = \"r\"\n";
        assert_eq!(
            config_findings(&events(bad)),
            [
                (2, "cargo-alias"),
                (3, "cargo-config"),
                (4, "cargo-config"),
                (5, "cargo-config")
            ]
        );
    }

    #[test]
    fn only_the_locked_xtask_command_is_allowed() {
        for src in [
            "alias.xtask='run --package xtask --locked --'",
            "alias={xtask='run --package xtask --locked --'}",
        ] {
            assert!(config_findings(&events(src)).is_empty());
        }
        for src in [
            "alias.xtask='run --package xtask --locked -- --config x'",
            "alias.xtask='-Z x'",
            "alias.xtask='run --manifest-path x'",
            "alias.xtask='+nightly run'",
            "alias.xtask=['run','--package','xtask','--locked','--']",
            "alias={b='build'}",
            "alias.xtask.extra=true",
            "[alias.xtask]",
            "[[alias]]",
            "alias=[]",
        ] {
            assert_eq!(config_findings(&events(src)), [(1, "cargo-alias")], "{src}");
        }
    }

    #[test]
    fn toolchain_files_are_rejected_without_reading_contents() {
        let root = std::env::temp_dir().join(format!("xtask-toolchain-{}", std::process::id()));
        fs::create_dir_all(root.join("sub")).unwrap();
        for name in [
            "rust-toolchain",
            "sub/RuSt-Toolchain.TOML",
            "sub/rust-toolchain.toml.example",
            "ruﬆ-toolchain.toml",
            "sub/ruﬅ-toolchain",
        ] {
            fs::write(root.join(name), [0xff]).unwrap();
        }
        let mut lines = Vec::new();
        check(&root, |line| lines.push(line.to_string())).unwrap();
        lines.sort();
        assert_eq!(
            lines,
            [
                "rust-toolchain:1:1: toolchain-file",
                "ruﬆ-toolchain.toml:1:1: toolchain-file",
                "sub/RuSt-Toolchain.TOML:1:1: toolchain-file",
                "sub/ruﬅ-toolchain:1:1: toolchain-file",
            ]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn links_and_build_scripts_beside_manifests_fail_the_check() {
        let root = std::env::temp_dir().join(format!("xtask-deps-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("pkg/src")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"pkg\"]\n",
        )
        .unwrap();
        fs::write(root.join("pkg/Cargo.toml"), "[package]\nname = \"p\"\n").unwrap();
        fs::write(root.join("pkg/src/build.rs"), "fn main() {}\n").unwrap();
        let mut lines = Vec::new();
        assert_eq!(
            check(&root, |line| lines.push(line.to_string()))
                .unwrap()
                .violations,
            0
        );
        fs::write(root.join("pkg/build.rs"), "fn main() {}\n").unwrap();
        symlink(root.join("pkg"), root.join("alias")).unwrap();
        symlink(root.join("pkg"), root.join("target")).unwrap();
        let outcome = check(&root, |line| lines.push(line.to_string())).unwrap();
        assert_eq!(outcome.violations, 3);
        assert_eq!(
            lines,
            [
                "alias:1:1: link",
                "pkg/build.rs:1:1: build-script",
                "target:1:1: link"
            ]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unsupported_forms_reject_entire_documents() {
        for src in [
            "package={name='a',build\n='gen.rs'}",
            "lib={proc-macro\n=true}",
            "target={'cfg(unix)'={build-dependencies\n={d={path='d'}}}}",
            "[dependencies]\nd={path\n='../../outside'}",
            "package={metadata={a\n=[\n[1],\n]}}\npatch.x.d={path='d'}",
            "alias={a\n=[\n['alias'],\n]}\nbuild.runner='x'",
            "package=[{name='a',source\n='registry'}]",
            "a={x # c\n=1}",
            "a={x=1, }",
            "a={x=\"\"\"one\ntwo\"\"\"}",
            r#"a="\e""#,
            r#"a="\x41""#,
            r#"a="\uD800""#,
            "a=@",
            "a=1 b=2",
            "a=[1 2]",
            "bad. = true",
        ] {
            assert!(toml::events(src).is_none(), "{src}");
        }
        assert!(toml::events("a=[\n{x='#',y=[1,2,]},\n]\nb='\\e\\x41'").is_some());
    }

    #[test]
    fn project_alias_and_target_forms() {
        assert_eq!(
            manifest("[project]\nbuild='gen.rs'\nworkspace='../../..'"),
            [(2, "build-script"), (3, "outside-path")]
        );
        assert!(manifest("project={build=false,workspace='../..'}").is_empty());
        for target in ["lib", "bin", "example", "test", "bench"] {
            for header in [format!("[{target}]"), format!("[[{target}]]")] {
                for (flag, types) in [("proc-macro", "crate-type"), ("proc_macro", "crate_type")] {
                    assert_eq!(
                        manifest(&format!("{header}\n{flag}=true\n{types}=['proc-macro']")),
                        [(2, "proc-macro"), (3, "proc-macro")]
                    );
                    assert!(
                        manifest(&format!("{header}\n{flag}=false\n{types}=['rlib']")).is_empty()
                    );
                }
            }
        }
    }

    #[test]
    fn workspace_member_globs() {
        for pattern in [
            "targe?/evil",
            "crates/*",
            "[t]arget/evil",
            "targe?/*",
            "**",
            "[",
            "]",
            "{",
            "}",
            "!",
            r"crates/\u002A",
        ] {
            for table in ["workspace", "project.workspace"] {
                for key in ["members", "default-members"] {
                    let src = format!(
                        r#"[{table}]
{key} = ["app", "{pattern}"]"#
                    );
                    assert_eq!(manifest(&src), [(2, "member-glob")], "{src}");
                    assert!(manifest(&format!("{table}.{key}=['app','crates/core']")).is_empty());
                }
            }
        }
        assert_eq!(
            manifest("[package]\nname='evil'\nversion='0.1.0'\nbuild='gen.rs'"),
            [(4, "build-script")]
        );
        assert_eq!(
            manifest("[package]\nname='evil'\nversion='0.1.0'\n[lib]\nproc-macro=true"),
            [(5, "proc-macro")]
        );
    }

    #[test]
    fn skipped_components_after_normalization() {
        for src in [
            "dependencies.d.path='target/evil'",
            "project.workspace='../.GiT'",
            "workspace.members=['./.RUNS/app']",
            "workspace.default-members=['a/../.shots/app']",
            "package.workspace='.ſhots'",
        ] {
            assert_eq!(
                manifest_findings(Path::new(""), &events(src)),
                [(1, "outside-path")]
            );
        }
        for name in ["target", "Target", ".runs", ".RUNS", ".shots", ".ſhots"] {
            let dir = Path::new("crates/m");
            assert!(escapes(dir, &format!("../../{name}/app")));
            assert!(!escapes(dir, &format!("../{name}/app")));
        }
        assert!(escapes(Path::new("x"), ".GiT/app"));
        assert!(manifest("workspace.members=['target/../app','targets/app','my.git']").is_empty());
    }

    #[test]
    fn special_names_follow_filesystem_case_folding() {
        let root = std::env::temp_dir().join(format!("xtask-fold-{}", std::process::id()));
        fs::create_dir_all(root.join(".CARGO")).unwrap();
        fs::create_dir_all(root.join("sub")).unwrap();
        for (name, src) in [
            ("Cargo.toml", "package.build=false"),
            ("Build.rs", ""),
            (".CARGO/Config.TOML", "[build]"),
            ("sub/cargo.toml", "package.build=true"),
            ("cargo.lock", "package=[{source='x'}]"),
        ] {
            fs::write(root.join(name), src).unwrap();
        }
        let mut lines = Vec::new();
        assert_eq!(
            check(&root, |line| lines.push(line.to_string()))
                .unwrap()
                .violations,
            4
        );
        assert!(
            lines
                .iter()
                .any(|line| line == "Build.rs:1:1: build-script")
        );
        fs::remove_dir_all(root).unwrap();
        for name in ["build.rſ", "Cargo.locK", ".CARGO/conﬁg", ".cargo/CONFIG"] {
            assert!(super::role(Path::new(name)).is_some());
        }
        assert!(super::role(Path::new("src/config")).is_none());
    }
}
