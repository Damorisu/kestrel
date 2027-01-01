use kestrel_proto::{Mode, Role};
use kestrel_sys::{
    lineage::{End, Lineage, ProcInfo, ancestors, arguments, proc_info, program},
    peer::{Code, Peer},
};
use std::ffi::{OsStr, OsString};
use std::path::Path;

const MAX_DEPTH: usize = 256;
const LAUNCHD: i32 = 1;
const PROVIDERS: [&str; 4] = ["claude", "codex", "agy", "gemini"];
const INTERPRETERS: [&str; 4] = ["node", "bun", "deno", "python"];
const TERMINALS: [&str; 6] = [
    "ghostty",
    "Terminal",
    "iTerm2",
    "alacritty",
    "kitty",
    "wezterm-gui",
];

struct Ancestor {
    info: ProcInfo,
    names: Option<Vec<String>>,
}

pub(super) fn judge(peer: &Peer, mode: Mode, own: &Code) -> Option<Role> {
    let code = peer.code().ok().filter(|code| code.hash == own.hash)?;
    if mode == Mode::Tools {
        return Some(Role::Tool);
    }
    let family = family(peer.pid).unwrap_or_default();
    let daemon = std::process::id().cast_signed();
    Some(role(mode, code.hardened, &family, daemon))
}

pub(super) fn provider<T>(pid: i32, running: impl Iterator<Item = (ProcInfo, T)>) -> Option<T> {
    unique(&family(pid)?, running)
}

pub(super) fn is_below(pid: i32, running: &[(i32, (i64, i32))]) -> bool {
    let known = |one: &Ancestor| running.contains(&(one.info.pid, one.info.start));
    !running.is_empty() && family(pid).is_none_or(|family| family.iter().skip(1).any(known))
}

fn unique<T>(family: &[Ancestor], running: impl Iterator<Item = (ProcInfo, T)>) -> Option<T> {
    let (_, above) = family.split_first()?;
    let mut matches = running.filter(|(process, _)| {
        above
            .iter()
            .any(|a| a.info.pid == process.pid && a.info.start == process.start)
    });
    let (_, only) = matches.next()?;
    matches.next().is_none().then_some(only)
}

fn stem(path: impl AsRef<OsStr>) -> Option<String> {
    let stem = Path::new(&path).file_stem()?;
    Some(stem.to_string_lossy().into_owned())
}

fn spelled(program: &Path) -> Vec<String> {
    let own = if program.starts_with("/Users") { 3 } else { 0 };
    let parts = program.iter().skip(own);
    let mut parts: Vec<_> = parts
        .map(|part| part.to_string_lossy().into_owned())
        .collect();
    parts.reverse();
    parts
}

fn names(pid: i32) -> Option<Vec<String>> {
    let program = program(pid).ok()?;
    let mut names = spelled(&program);
    let name = names.first()?;
    let runs_scripts = INTERPRETERS.iter().any(|each| name.starts_with(each));
    if runs_scripts {
        let words: Vec<OsString> = arguments(pid, 4).ok()?;
        names.extend(words.iter().filter_map(stem));
    }
    Some(names)
}

fn family(pid: i32) -> Option<Vec<Ancestor>> {
    let Ok(Lineage {
        chain,
        end: End::Root,
    }) = ancestors(pid, MAX_DEPTH)
    else {
        return None;
    };
    let known = chain.into_iter().filter(|info| info.pid != LAUNCHD);
    let known = known.map(|info| {
        let names = names(info.pid);
        let same = proc_info(info.pid).ok()? == Some(info);
        same.then_some(Ancestor { info, names })
    });
    known.collect()
}

fn is_provider(name: &str) -> bool {
    PROVIDERS.contains(&name) || name.starts_with("codex-")
}

fn role(mode: Mode, hardened: bool, family: &[Ancestor], daemon: i32) -> Role {
    let Some((peer, above)) = family.split_first() else {
        return Role::Tool;
    };
    let is_agent = |ancestor: &Ancestor| match &ancestor.names {
        _ if ancestor.info.pid == daemon => true,
        Some(names) => names.iter().any(|name| is_provider(name)),
        None => ancestor.info.uid != 0,
    };
    let top = above.last().and_then(|top| top.names.as_ref()?.first());
    let in_terminal = top.is_some_and(|name| TERMINALS.contains(&name.as_str()));
    if above.iter().any(is_agent) {
        Role::Tool
    } else if mode == Mode::Window && hardened {
        Role::App
    } else if peer.info.terminal && in_terminal {
        Role::Client
    } else {
        Role::Tool
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAEMON: i32 = 900;

    fn ancestor(pid: i32, uid: u32, names: Option<&[&str]>) -> Ancestor {
        Ancestor {
            info: ProcInfo {
                pid,
                ppid: 1,
                uid,
                start: (0, 0),
                terminal: true,
            },
            names: names.map(|names| names.iter().map(|name| (*name).to_owned()).collect()),
        }
    }

    fn chain(above: &[&[&str]]) -> Vec<Ancestor> {
        let own = ancestor(100, 501, Some(&["kestrel"]));
        let above = (101..).zip(above);
        let above = above.map(|(pid, names)| ancestor(pid, 501, Some(names)));
        [own].into_iter().chain(above).collect()
    }

    #[test]
    fn exactly_one_live_provider_above_the_peer() {
        let f = chain(&[&["sh"], &["claude"]]);
        let a = (f[1].info, 1);
        let b = (f[2].info, 2);
        assert_eq!(unique(&f, [b].into_iter()), Some(2));
        assert_eq!(unique(&f, [a, b].into_iter()), None);
        assert_eq!(unique(&f, [(f[0].info, 3)].into_iter()), None);
        let mut recycled = b;
        recycled.0.start.0 += 1;
        assert_eq!(unique(&f, [recycled].into_iter()), None);
    }

    #[test]
    fn a_program_is_known_by_the_folders_it_lies_in() {
        for (path, known) in [
            ("Users/claude/.local/share/claude/versions/2.1.337", true),
            ("opt/homebrew/Caskroom/codex/0.180/bin/run", true),
            ("Users/claude/bin/zsh", false),
            ("Applications/Ghostty.app/Contents/MacOS/ghostty", false),
        ] {
            let names = spelled(&Path::new("/").join(path));
            assert_eq!(names.iter().any(|name| is_provider(name)), known, "{path}");
        }
        let ghostty = spelled(Path::new(
            "/Applications/Ghostty.app/Contents/MacOS/ghostty",
        ));
        assert_eq!(ghostty.first().map(String::as_str), Some("ghostty"));
    }

    #[test]
    fn only_what_is_below_a_helper_is_below() {
        let (own, parent) = (
            std::process::id().cast_signed(),
            std::os::unix::process::parent_id(),
        );
        let parent = proc_info(parent.cast_signed()).unwrap().unwrap();
        let known = proc_info(own).unwrap().unwrap();
        assert!(is_below(own, &[(parent.pid, parent.start)]));
        assert!(!is_below(own, &[(parent.pid, (parent.start.0 + 1, 0))]));
        assert!(!is_below(own, &[(known.pid, known.start)]));
        assert!(!is_below(own, &[]));
        assert!(is_below(-1, &[(known.pid, known.start)]));
    }

    #[test]
    fn a_window_from_the_desktop_is_the_app_only_when_hardened() {
        let family = chain(&[]);
        assert_eq!(role(Mode::Window, true, &family, DAEMON), Role::App);
        assert_eq!(role(Mode::Window, false, &family, DAEMON), Role::Tool);
        assert_eq!(role(Mode::Command, true, &family, DAEMON), Role::Tool);
        assert_eq!(role(Mode::Window, true, &[], DAEMON), Role::Tool);
    }

    #[test]
    fn a_command_from_a_known_terminal_is_a_client() {
        for terminal in TERMINALS {
            let mut family = chain(&[&["zsh"], &["login"], &[terminal]]);
            assert_eq!(role(Mode::Command, true, &family, DAEMON), Role::Client);
            assert_eq!(role(Mode::Window, false, &family, DAEMON), Role::Client);
            if let Some(own) = family.first_mut() {
                own.info.terminal = false;
            }
            assert_eq!(role(Mode::Command, true, &family, DAEMON), Role::Tool);
        }
        for top in ["tmux", "sshd", "Ghostty", "ghostty-evil", "zsh"] {
            let family = chain(&[&["zsh"], &[top]]);
            assert_eq!(role(Mode::Command, true, &family, DAEMON), Role::Tool);
        }
    }

    #[test]
    fn an_agent_or_the_daemon_above_makes_it_a_tool() {
        let providers: [&[&str]; 7] = [
            &["claude"],
            &["codex"],
            &["codex-aarch64-apple-darwin"],
            &["agy"],
            &["gemini"],
            &["node", "node", "gemini"],
            &["python3.13", "python3", "-I", "claude"],
        ];
        for provider in providers {
            let family = chain(&[&["zsh"], provider, &["zsh"], &["ghostty"]]);
            for mode in [Mode::Window, Mode::Command] {
                assert_eq!(role(mode, true, &family, DAEMON), Role::Tool);
            }
        }
        let family = chain(&[&["zsh"], &["node", "server"], &["ghostty"]]);
        assert_eq!(role(Mode::Command, true, &family, DAEMON), Role::Client);
        let mut family = chain(&[&["zsh"], &["ghostty"]]);
        if let Some(shell) = family.get_mut(1) {
            shell.info.pid = DAEMON;
        }
        assert_eq!(role(Mode::Window, true, &family, DAEMON), Role::Tool);
    }

    #[test]
    fn an_unreadable_ancestor_is_only_passed_over_when_it_is_root() {
        for (uid, expected) in [(0, Role::Client), (501, Role::Tool), (502, Role::Tool)] {
            let mut family = chain(&[&["zsh"], &["login"], &["ghostty"]]);
            if let Some(login) = family.get_mut(2) {
                *login = ancestor(102, uid, None);
            }
            assert_eq!(role(Mode::Command, true, &family, DAEMON), expected);
        }
    }

    #[test]
    fn a_real_lineage_starts_with_the_program_itself() {
        let own = std::process::id().cast_signed();
        let family = family(own).unwrap();
        assert_eq!(family.first().map(|one| one.info.pid), Some(own));
        assert!(family.iter().all(|one| one.info.pid != LAUNCHD));
        let program = std::env::current_exe().unwrap();
        let expected = program.file_name().map(|name| name.to_string_lossy());
        let names = family.first().and_then(|one| one.names.as_ref()?.first());
        assert_eq!(names.map(String::as_str), expected.as_deref());
    }
}
