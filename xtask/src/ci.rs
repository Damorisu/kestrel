use crate::out;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

struct Step {
    name: &'static str,
    args: &'static [&'static str],
    deny_warning_lines: bool,
}

const STEPS: &[Step] = &[
    Step {
        name: "fmt",
        args: &["fmt", "--all", "--check"],
        deny_warning_lines: false,
    },
    Step {
        name: "clippy",
        args: &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
        deny_warning_lines: false,
    },
    Step {
        name: "build",
        args: &[
            "build",
            "--workspace",
            "--release",
            "--locked",
            "--color",
            "never",
        ],
        deny_warning_lines: true,
    },
    Step {
        name: "test",
        args: &["test", "--workspace", "--release", "--locked"],
        deny_warning_lines: false,
    },
];

pub fn run(root: &Path) -> ExitCode {
    let Some(cargo) = cargo_path() else {
        out::error("ci: CARGO is not an absolute path; run it through `cargo xtask`");
        return ExitCode::FAILURE;
    };
    for step in STEPS {
        let started = Instant::now();
        if !run_step(&cargo, root, step) {
            out::line(format_args!("ci: {} failed", step.name));
            return ExitCode::FAILURE;
        }
        out::line(format_args!(
            "ci: {} ok ({:.1}s)",
            step.name,
            started.elapsed().as_secs_f64()
        ));
    }
    ExitCode::SUCCESS
}

fn cargo_path() -> Option<PathBuf> {
    let cargo = PathBuf::from(std::env::var_os("CARGO")?);
    cargo.is_absolute().then_some(cargo)
}

fn run_step(cargo: &Path, root: &Path, step: &Step) -> bool {
    let mut command = Command::new(cargo);
    command.args(step.args).current_dir(root);
    if step.deny_warning_lines {
        command.stderr(Stdio::piped());
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            out::error(format_args!("ci: could not start cargo: {error}"));
            return false;
        }
    };
    let warned = child
        .stderr
        .take()
        .is_some_and(|stderr| relay_and_find_warning(stderr, &mut std::io::stderr().lock()));
    match child.wait() {
        Ok(status) => status.success() && !warned,
        Err(error) => {
            out::error(format_args!("ci: cargo did not finish: {error}"));
            false
        }
    }
}

fn relay_and_find_warning(from: impl Read, to: &mut impl Write) -> bool {
    let mut reader = BufReader::new(from);
    let mut line = Vec::new();
    let mut warned = false;
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => return warned,
            Ok(_) => {
                let _ = to.write_all(&line);
                warned |= line.trim_ascii_start().starts_with(b"warning");
            }
            Err(_) => return true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{STEPS, relay_and_find_warning};

    #[test]
    fn cargo_steps_are_locked_and_the_checked_build_is_uncolored() {
        for step in STEPS.iter().filter(|step| step.name != "fmt") {
            assert!(step.args.contains(&"--locked"), "{}", step.name);
        }
        for step in STEPS.iter().filter(|step| step.deny_warning_lines) {
            assert!(step.args.windows(2).any(|w| w == ["--color", "never"]));
        }
    }

    #[test]
    fn warning_lines_are_found_and_everything_is_relayed() {
        let input = b"   Compiling kestrel\nwarning: unused variable: `x`\n";
        let mut relayed = Vec::new();
        assert!(relay_and_find_warning(&input[..], &mut relayed));
        assert_eq!(relayed, input);
        assert!(relay_and_find_warning(
            &b"warning: `kestrel` generated 1 warning"[..],
            &mut Vec::new()
        ));
    }

    #[test]
    fn clean_output_has_no_warning() {
        let input = b"   Compiling kestrel v0.0.0\n    Finished `release` profile\n";
        assert!(!relay_and_find_warning(&input[..], &mut Vec::new()));
        assert!(!relay_and_find_warning(&b""[..], &mut Vec::new()));
    }
}
