use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

const USAGE: &str = "usage: kestrel [--version | --help]";

#[derive(Debug, PartialEq, Eq)]
enum Invocation {
    Help,
    Version,
    Invalid,
}

fn parse(args: &[OsString]) -> Invocation {
    match args {
        [] => Invocation::Help,
        [only] if only == "--help" => Invocation::Help,
        [only] if only == "--version" => Invocation::Version,
        _ => Invocation::Invalid,
    }
}

fn emit(mut out: impl Write, text: &str, code: u8) -> ExitCode {
    match writeln!(out, "{text}") {
        Ok(()) => ExitCode::from(code),
        Err(_) => ExitCode::FAILURE,
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse(&args) {
        Invocation::Help => emit(std::io::stdout(), USAGE, 0),
        Invocation::Version => emit(
            std::io::stdout(),
            &format!("kestrel {}", env!("CARGO_PKG_VERSION")),
            0,
        ),
        Invocation::Invalid => emit(std::io::stderr(), USAGE, 2),
    }
}

#[cfg(test)]
mod tests {
    use super::{Invocation, parse};
    use std::ffi::OsString;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_arguments_show_help() {
        assert_eq!(parse(&args(&[])), Invocation::Help);
    }

    #[test]
    fn known_flags_are_recognized() {
        assert_eq!(parse(&args(&["--help"])), Invocation::Help);
        assert_eq!(parse(&args(&["--version"])), Invocation::Version);
    }

    #[test]
    fn anything_else_is_invalid() {
        assert_eq!(parse(&args(&["--Version"])), Invocation::Invalid);
        assert_eq!(parse(&args(&["--help", "--version"])), Invocation::Invalid);
        assert_eq!(parse(&args(&["run"])), Invocation::Invalid);
    }
}
