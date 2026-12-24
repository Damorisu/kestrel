use crate::out;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

enum Action {
    Cargo {
        args: &'static [&'static str],
        deny_warning_lines: bool,
    },
    Check(fn(&Path) -> bool),
}

struct Step {
    name: &'static str,
    action: Action,
}

const STEPS: &[Step] = &[
    Step {
        name: "fmt",
        action: Action::Cargo {
            args: &["fmt", "--all", "--check"],
            deny_warning_lines: false,
        },
    },
    Step {
        name: "clippy",
        action: Action::Cargo {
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
    },
    Step {
        name: "build",
        action: Action::Cargo {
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
    },
    Step {
        name: "test",
        action: Action::Cargo {
            args: &["test", "--workspace", "--release", "--locked"],
            deny_warning_lines: false,
        },
    },
    Step {
        name: "speed",
        action: Action::Cargo {
            args: &[
                "test",
                "--workspace",
                "--release",
                "--locked",
                "--",
                "--ignored",
                "speed_",
                "--test-threads=1",
                "--nocapture",
            ],
            deny_warning_lines: false,
        },
    },
    Step {
        name: "gen-unicode --check",
        action: Action::Check(crate::unicode::check),
    },
    Step {
        name: "check-comments",
        action: Action::Check(crate::comments::run),
    },
    Step {
        name: "check-deps",
        action: Action::Check(crate::deps::run),
    },
    Step {
        name: "check-unsafe",
        action: Action::Check(crate::unsafe_check::run),
    },
    Step {
        name: "scan-secrets",
        action: Action::Check(crate::secrets::run),
    },
    Step {
        name: "fuzz",
        action: Action::Check(|root| fuzz(root, 1)),
    },
];

const WARNING: &[u8] = b"warning";

pub fn run(root: &Path) -> ExitCode {
    let Some(cargo) = cargo_path() else {
        out::error("ci: CARGO is not an absolute path; run it through `cargo xtask`");
        return ExitCode::FAILURE;
    };
    for step in STEPS {
        let started = Instant::now();
        let passed = match step.action {
            Action::Cargo {
                args,
                deny_warning_lines,
            } => run_cargo(Command::new(&cargo).args(args), root, deny_warning_lines),
            Action::Check(check) => check(root),
        };
        if !passed {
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

pub fn cargo(root: &Path, args: &[&str]) -> bool {
    let Some(cargo) = cargo_path() else {
        out::error("cargo: CARGO is not an absolute path; run it through `cargo xtask`");
        return false;
    };
    run_cargo(Command::new(cargo).args(args), root, false)
}

pub fn fuzz(root: &Path, seconds: u64) -> bool {
    let Some(cargo) = cargo_path() else {
        out::error("fuzz: CARGO is not an absolute path");
        return false;
    };
    run_cargo(
        Command::new(cargo)
            .args([
                "test",
                "--workspace",
                "--release",
                "--locked",
                "--",
                "--ignored",
                "fuzz_",
            ])
            .env("KESTREL_FUZZ_SECONDS", seconds.to_string())
            .env("KESTREL_FUZZ_DIR", root.join("target/fuzz")),
        root,
        false,
    )
}

fn run_cargo(command: &mut Command, root: &Path, deny_warning_lines: bool) -> bool {
    let spawned = command
        .current_dir(root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            out::error(format_args!("ci: could not start cargo: {error}"));
            return false;
        }
    };
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    };
    let mut scan = WarningScan::default();
    let relayed = std::thread::scope(|scope| {
        let stdout_relay = scope.spawn(|| relay(stdout, &mut std::io::stdout(), None));
        let stderr_relayed = relay(
            stderr,
            &mut std::io::stderr(),
            deny_warning_lines.then_some(&mut scan),
        );
        stdout_relay.join().unwrap_or(false) && stderr_relayed
    });
    match child.wait() {
        Ok(status) => status.success() && relayed && !scan.found,
        Err(error) => {
            out::error(format_args!("ci: cargo did not finish: {error}"));
            false
        }
    }
}

fn relay(mut from: impl Read, to: &mut impl Write, mut scan: Option<&mut WarningScan>) -> bool {
    let mut buffer = [0u8; 8192];
    loop {
        match from.read(&mut buffer) {
            Ok(0) => return true,
            Ok(count) => {
                let chunk = buffer.get(..count).unwrap_or(&[]);
                let _ = to.write_all(chunk);
                if let Some(scan) = &mut scan {
                    scan.feed(chunk);
                }
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
}

#[derive(Clone, Copy, Default)]
enum ScanState {
    #[default]
    LineStart,
    Matching(usize),
    Skip,
}

#[derive(Default)]
struct WarningScan {
    state: ScanState,
    found: bool,
}

impl WarningScan {
    fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.state = match (self.state, byte) {
                (_, b'\n') => ScanState::LineStart,
                (ScanState::LineStart, b' ' | b'\t' | b'\r') => ScanState::LineStart,
                (ScanState::LineStart, _) => self.advance(0, byte),
                (ScanState::Matching(matched), _) => self.advance(matched, byte),
                (ScanState::Skip, _) => ScanState::Skip,
            };
        }
    }

    fn advance(&mut self, matched: usize, byte: u8) -> ScanState {
        if WARNING.get(matched) != Some(&byte) {
            return ScanState::Skip;
        }
        if matched + 1 == WARNING.len() {
            self.found = true;
            return ScanState::Skip;
        }
        ScanState::Matching(matched + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, STEPS, WarningScan, relay};
    use std::io::{self, Read, Write};

    fn scanned(chunks: &[&[u8]]) -> bool {
        let mut scan = WarningScan::default();
        for chunk in chunks {
            scan.feed(chunk);
        }
        scan.found
    }

    #[test]
    fn unicode_check_follows_test() {
        let names: Vec<_> = STEPS.iter().map(|step| step.name).collect();
        assert_eq!(
            &names[3..7],
            ["test", "speed", "gen-unicode --check", "check-comments"]
        );
    }

    #[test]
    fn fuzz_is_last() {
        assert_eq!(STEPS.last().map(|step| step.name), Some("fuzz"));
    }

    #[test]
    fn cargo_steps_are_locked_and_the_checked_build_is_uncolored() {
        for step in STEPS {
            let Action::Cargo {
                args,
                deny_warning_lines,
            } = step.action
            else {
                continue;
            };
            if step.name != "fmt" {
                assert!(args.contains(&"--locked"), "{}", step.name);
            }
            if deny_warning_lines {
                assert!(args.windows(2).any(|w| w == ["--color", "never"]));
            }
        }
    }

    #[test]
    fn warning_lines_are_found_even_across_chunks() {
        assert!(scanned(&[b"   Compiling kestrel\nwarning: unused\n"]));
        assert!(scanned(&[
            b"  \twarn",
            b"ing: `kestrel` generated 1 warning"
        ]));
    }

    #[test]
    fn warning_must_open_the_line() {
        assert!(!scanned(&[
            b"note: warning text\n",
            b"   Compiling warning-free\n"
        ]));
        assert!(!scanned(&[b"warnin\n", b"g\n"]));
        assert!(!scanned(&[b""]));
    }

    #[test]
    fn long_lines_keep_constant_state() {
        let long = vec![b'x'; 100_000];
        assert!(!scanned(&[&long, &long]));
        assert!(scanned(&[&long, b"\nwarning: late\n"]));
    }

    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }
    }

    struct Broken;

    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("broken"))
        }
    }

    #[test]
    fn relay_copies_everything_and_survives_a_closed_sink() {
        let input = b"line one\nwarning: two\n";
        let mut copied = Vec::new();
        let mut scan = WarningScan::default();
        assert!(relay(&input[..], &mut copied, Some(&mut scan)));
        assert_eq!(copied, input);
        assert!(scan.found);
        let mut scan = WarningScan::default();
        assert!(relay(&input[..], &mut Closed, Some(&mut scan)));
        assert!(scan.found);
    }

    #[test]
    fn read_errors_fail_the_relay() {
        assert!(!relay(Broken, &mut Vec::new(), None));
    }
}
