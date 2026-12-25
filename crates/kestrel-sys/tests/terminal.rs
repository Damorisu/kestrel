#![cfg(test)]

use kestrel_sys::terminal::take_terminal;
use std::io::stdin;
use std::os::fd::AsFd;
use std::process::{Command, Stdio};

const CHILD: &str = "KESTREL_TERMINAL_TEST_CHILD";

fn holds_the_terminal() -> bool {
    let own = std::process::id().to_string();
    let told = Command::new("/bin/ps")
        .args(["-o", "tpgid=,pgid=", "-p", &own])
        .output()
        .unwrap();
    let told = String::from_utf8(told.stdout).unwrap();
    let mut groups = told.split_whitespace();
    let (front, own) = (groups.next().unwrap(), groups.next().unwrap());
    front == own
}

#[test]
fn a_terminal_left_to_a_dead_shell_is_taken_back() {
    if std::env::var_os(CHILD).is_some() {
        assert!(holds_the_terminal());
        let shell = Command::new("/bin/zsh")
            .args(["-f", "-i", "-c", "kill -9 $$"])
            .status();
        assert!(!shell.unwrap().success());
        assert!(!holds_the_terminal());
        take_terminal(stdin().as_fd()).unwrap();
        assert!(holds_the_terminal());
        return;
    }
    let done = Command::new("/usr/bin/script")
        .args(["-q", "/dev/null"])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", "a_terminal_left_to_a_dead_shell_is_taken_back"])
        .env(CHILD, "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let told = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && told.contains("1 passed"), "{told}");
}

#[test]
fn something_else_than_a_terminal_is_refused() {
    let file = std::fs::File::open("/dev/null").unwrap();
    assert!(take_terminal(file.as_fd()).is_err());
}
