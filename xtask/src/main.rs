mod ci;
mod out;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask ci";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Some(root) = repo_root() else {
        out::error("xtask: cannot locate the repository root");
        return ExitCode::FAILURE;
    };
    match args.as_slice() {
        [command] if command == "ci" => ci::run(&root),
        _ => {
            out::error(USAGE);
            ExitCode::from(2)
        }
    }
}

fn repo_root() -> Option<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
}
