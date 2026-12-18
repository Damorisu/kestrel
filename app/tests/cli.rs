use std::error::Error;
use std::process::Command;

type TestResult = Result<(), Box<dyn Error>>;

const USAGE_LINE: &str = "usage: kestrel [--version | --help]\n";

#[test]
fn version_prints_package_version() -> TestResult {
    let out = Command::new(env!("CARGO_BIN_EXE_kestrel"))
        .arg("--version")
        .output()?;
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8(out.stdout)?, "kestrel 0.0.0\n");
    assert!(out.stderr.is_empty());
    Ok(())
}

#[test]
fn help_and_no_arguments_print_usage() -> TestResult {
    for args in [&["--help"][..], &[][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_kestrel"))
            .args(args)
            .output()?;
        assert_eq!(out.status.code(), Some(0));
        assert_eq!(String::from_utf8(out.stdout)?, USAGE_LINE);
        assert!(out.stderr.is_empty());
    }
    Ok(())
}

#[test]
fn unknown_argument_fails_with_usage_on_stderr() -> TestResult {
    let out = Command::new(env!("CARGO_BIN_EXE_kestrel"))
        .arg("--bogus")
        .output()?;
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert_eq!(String::from_utf8(out.stderr)?, USAGE_LINE);
    Ok(())
}
