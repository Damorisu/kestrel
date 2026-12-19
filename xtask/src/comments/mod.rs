mod cursor;
pub mod rust;
mod shell;
mod toml;
mod yaml;

use crate::files::{self, Text};
use crate::out;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    RustLineComment,
    RustBlockComment,
    RustDocAttribute,
    ShellComment,
    TomlComment,
    YamlComment,
    WorkflowForm,
    NotUtf8,
    NestingLimit,
    ShellForm,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::RustLineComment => "rust-line-comment",
            Kind::RustBlockComment => "rust-block-comment",
            Kind::RustDocAttribute => "rust-doc-attribute",
            Kind::ShellComment => "shell-comment",
            Kind::TomlComment => "toml-comment",
            Kind::YamlComment => "yaml-comment",
            Kind::WorkflowForm => "workflow-form",
            Kind::NotUtf8 => "not-utf8",
            Kind::NestingLimit => "nesting-limit",
            Kind::ShellForm => "shell-form",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub column: usize,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    Rust,
    Toml,
    Yaml { workflow: bool },
    Shell,
}

fn language(path: &Path) -> Option<Language> {
    let name = path.file_name().and_then(|name| name.to_str());
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("rs") => Some(Language::Rust),
        Some("toml") => Some(Language::Toml),
        Some("yml" | "yaml") => Some(Language::Yaml {
            workflow: path.starts_with(".github/workflows")
                || matches!(name, Some("action.yml" | "action.yaml")),
        }),
        Some("sh" | "bash" | "zsh") => Some(Language::Shell),
        _ => None,
    }
}

fn findings(language: Language, text: &str) -> Vec<Finding> {
    match language {
        Language::Rust => rust::comments(text),
        Language::Toml => toml::comments(text),
        Language::Yaml { workflow } => yaml::comments(text, workflow),
        Language::Shell => shell::comments(text, true),
    }
}

pub fn run(root: &Path) -> bool {
    match check(root, |line| out::line(line)) {
        Ok(outcome) => {
            out::line(format_args!(
                "check-comments: {} files, {} violations",
                outcome.checked, outcome.violations
            ));
            outcome.violations == 0
        }
        Err(message) => {
            out::error(format_args!("check-comments: {message}"));
            false
        }
    }
}

struct Outcome {
    checked: usize,
    violations: usize,
}

fn check(root: &Path, mut emit: impl FnMut(std::fmt::Arguments)) -> Result<Outcome, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("cannot resolve root: {error}"))?;
    let paths = files::list(&root).map_err(|error| format!("cannot list files: {error}"))?;
    let mut outcome = Outcome {
        checked: 0,
        violations: 0,
    };
    for path in &paths {
        let named = language(path);
        let wanted = |head: &[u8]| {
            named.is_some() || shell::has_shell_shebang(&String::from_utf8_lossy(head))
        };
        let found = match files::read(&root, path, wanted) {
            Ok(Text::Read(text)) => findings(named.unwrap_or(Language::Shell), &text),
            Ok(Text::NotUtf8) => vec![Finding {
                line: 1,
                column: 1,
                kind: Kind::NotUtf8,
            }],
            Ok(Text::Unwanted) => continue,
            Err(error) => return Err(format!("cannot read {}: {error}", out::path(path))),
        };
        outcome.checked += 1;
        outcome.violations += found.len();
        let shown = out::path(path);
        for finding in found {
            emit(format_args!(
                "{shown}:{}:{}: {}",
                finding.line,
                finding.column,
                finding.kind.name()
            ));
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::{Language, check, language};
    use std::path::Path;

    #[test]
    fn languages_follow_extensions() {
        assert_eq!(language(Path::new("a/b.rs")), Some(Language::Rust));
        assert_eq!(language(Path::new("Cargo.toml")), Some(Language::Toml));
        assert_eq!(
            language(Path::new(".github/workflows/ci.yml")),
            Some(Language::Yaml { workflow: true })
        );
        assert_eq!(
            language(Path::new(".github/actions/setup/action.yml")),
            Some(Language::Yaml { workflow: true })
        );
        assert_eq!(
            language(Path::new("docs/x.yaml")),
            Some(Language::Yaml { workflow: false })
        );
        assert_eq!(language(Path::new("tool.sh")), Some(Language::Shell));
        assert_eq!(language(Path::new("bin/tool")), None);
        assert_eq!(language(Path::new("Cargo.lock")), None);
        assert_eq!(language(Path::new("README.md")), None);
    }

    #[test]
    fn shebang_scripts_and_non_utf8_sources_are_checked() {
        let root = std::env::temp_dir().join(format!("xtask-comments-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin/tool"), "#!/bin/sh\n# note\n").unwrap();
        std::fs::write(root.join("notes.md"), "# Title\n").unwrap();
        std::fs::write(root.join("image.png"), [0x89, b'P', b'N', b'G', 0xff]).unwrap();
        std::fs::write(root.join("latin.sh"), [b'e', b'c', b'h', b'o', b' ', 0xe9]).unwrap();
        let mut lines = Vec::new();
        let outcome = check(&root, |line| lines.push(line.to_string())).unwrap();
        assert_eq!(outcome.violations, 2);
        assert_eq!(outcome.checked, 2);
        assert_eq!(
            lines,
            ["bin/tool:2:1: shell-comment", "latin.sh:1:1: not-utf8"]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
