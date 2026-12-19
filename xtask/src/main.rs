mod ci;
mod comments;
mod cursor;
mod deps;
mod files;
mod out;
mod report;
mod secrets;
mod toml;
mod unsafe_check;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str =
    "usage: cargo xtask <ci | check-comments | check-deps | check-unsafe | scan-secrets>";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Some(root) = repo_root() else {
        out::error("xtask: cannot locate the repository root");
        return ExitCode::FAILURE;
    };
    match args.as_slice() {
        [command] if command == "ci" => ci::run(&root),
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

fn repo_root() -> Option<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
}
