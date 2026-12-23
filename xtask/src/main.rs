mod bundle;
mod ci;
mod comments;
mod cursor;
mod deps;
mod files;
mod out;
mod render;
mod report;
mod secrets;
mod toml;
mod unicode;
mod unsafe_check;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask <ci | bundle | render | gen-unicode [--check] | check-comments | check-deps | check-unsafe | scan-secrets | fuzz [--seconds N]>";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Some(root) = repo_root() else {
        out::error("xtask: cannot locate the repository root");
        return ExitCode::FAILURE;
    };
    match args.as_slice() {
        [command] if command == "ci" => ci::run(&root),
        [command] if command == "bundle" => verdict(bundle::run(&root)),
        [command] if command == "render" => verdict(render::run(&root)),
        [command] if command == "gen-unicode" => verdict(unicode::run(&root, false)),
        [command, flag] if command == "gen-unicode" && flag == "--check" => {
            verdict(unicode::check(&root))
        }
        [command, rest @ ..] if command == "fuzz" => match seconds(rest) {
            Some(n) => verdict(ci::fuzz(&root, n)),
            None => {
                out::error(USAGE);
                ExitCode::from(2)
            }
        },
        [command] if command == "check-comments" => verdict(comments::run(&root)),
        [command] if command == "check-deps" => verdict(deps::run(&root)),
        [command] if command == "check-unsafe" => verdict(unsafe_check::run(&root)),
        [command] if command == "scan-secrets" => verdict(secrets::run(&root)),
        _ => {
            out::error(USAGE);
            ExitCode::from(2)
        }
    }
}

fn verdict(passed: bool) -> ExitCode {
    if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn seconds(args: &[OsString]) -> Option<u64> {
    match args {
        [] => Some(10),
        [flag, value] if flag == "--seconds" => value
            .to_str()?
            .parse()
            .ok()
            .filter(|n| (1..=3600).contains(n)),
        _ => None,
    }
}

fn repo_root() -> Option<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::seconds;

    #[test]
    fn seconds_bounds() {
        assert_eq!(seconds(&[]), Some(10));
        for (input, want) in [
            ("0", None),
            ("1", Some(1)),
            ("3600", Some(3600)),
            ("3601", None),
            ("abc", None),
        ] {
            assert_eq!(seconds(&["--seconds".into(), input.into()]), want);
        }
        assert_eq!(seconds(&["--seconds".into()]), None);
    }
}
