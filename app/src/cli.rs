use crate::daemon::now;
use crate::link::{Caller, Trouble, Wire};
use crate::{Error, daemon, terminal};
use kestrel_proto::{Call, Mode, Project, Refusal, Reply, Status, is_path};
use std::ffi::OsString;
use std::io::{Write, stdout};
use std::path::{Path, PathBuf, absolute};
use std::process::ExitCode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Daemon,
    Status,
    Stop,
    Projects,
    Add(OsString),
    Terminal(OsString),
}

fn trouble(trouble: Trouble) -> Error {
    match trouble {
        Trouble::Absent => Error::Daemon("cannot be started"),
        Trouble::Broken => Error::Daemon("does not answer"),
        Trouble::Refused(refusal) => Error::Refused(refusal),
    }
}

fn print(text: &str) -> Result<(), Error> {
    let mut out = stdout().lock();
    writeln!(out, "{text}").map_err(|_| Error::Output("stdout"))
}

fn uptime(milliseconds: u64) -> String {
    let minutes = milliseconds / 60_000;
    match (minutes / 1_440, minutes / 60 % 24, minutes % 60) {
        (0, 0, minutes) => format!("{minutes}m"),
        (0, hours, minutes) => format!("{hours}h{minutes}m"),
        (days, hours, _) => format!("{days}d{hours}h"),
    }
}

fn describe(status: Status, role: &str) -> String {
    let up = uptime(now().saturating_sub(status.started));
    let Status {
        pid,
        windows,
        projects,
        ..
    } = status;
    format!("running  pid {pid}  up {up}  windows {windows}  projects {projects}  role {role}")
}

fn list(projects: &[Project]) -> String {
    let spaces = projects.iter().flat_map(|project| {
        let open = project.spaces.iter().filter(|space| !space.archived);
        open.map(|space| {
            let branch = match &space.branch {
                _ if space.missing => "missing",
                Some(branch) => branch,
                None => "-",
            };
            format!("{}\t{branch}\t{}", project.name, space.path)
        })
    });
    spaces.collect::<Vec<_>>().join("\n")
}

pub(crate) fn run(command: Command, home: &Path) -> Result<ExitCode, Error> {
    let caller = Caller::new(home.to_owned());
    let join = || caller.join(Mode::Command).map_err(trouble);
    match command {
        Command::Daemon => daemon::run(home).map_err(Error::Daemon)?,
        Command::Status => match Wire::connect(home, Mode::Command) {
            Err(Trouble::Absent) => {
                print("not running")?;
                return Ok(ExitCode::FAILURE);
            }
            wire => {
                let mut wire = wire.map_err(trouble)?;
                if let Reply::Status(status) = wire.ask(Call::Status).map_err(trouble)? {
                    let role = wire.role.name();
                    print(&describe(status, role))?;
                }
            }
        },
        Command::Stop => caller.stop().map_err(trouble)?,
        Command::Projects => {
            let reply = join()?.ask(Call::Watch).map_err(trouble)?;
            if let Reply::Overview(overview) = reply
                && !overview.projects.is_empty()
            {
                print(&list(&overview.projects))?;
            }
        }
        Command::Add(folder) => {
            let path = absolute(PathBuf::from(folder)).ok();
            let path = path.and_then(|path| path.into_os_string().into_string().ok());
            let path = path.filter(|path| is_path(path));
            let path = path.ok_or(Error::Refused(Refusal::Unusable))?;
            match join()?.ask(Call::Add { path }) {
                Ok(_) | Err(Trouble::Refused(Refusal::Taken(_))) => {}
                Err(other) => return Err(trouble(other)),
            }
        }
        Command::Terminal(id) => {
            let _ = terminal::run(home, &id);
            return Err(Error::Daemon("cannot start a shell"));
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_base::id::Id;
    use kestrel_proto::Space;

    #[test]
    fn times_are_told_in_the_largest_units() {
        let minute = 60_000;
        for (time, told) in [
            (0, "0m"),
            (59_999, "0m"),
            (59 * minute, "59m"),
            (61 * minute, "1h1m"),
            (25 * 60 * minute, "1d1h"),
        ] {
            assert_eq!(uptime(time), told);
        }
    }

    #[test]
    fn every_space_is_one_line_with_its_branch() {
        let space = |path: &str, branch: Option<&str>, missing| Space {
            id: Id::new().unwrap(),
            name: "기본".to_owned(),
            path: path.to_owned(),
            branch: branch.map(str::to_owned),
            missing,
            archived: false,
        };
        let project = Project {
            id: Id::new().unwrap(),
            name: "새 매".to_owned(),
            spaces: vec![
                space("/a b", Some("main"), false),
                space("/c", None, false),
                space("/d", None, true),
                Space {
                    archived: true,
                    ..space("/e", Some("old"), false)
                },
            ],
        };
        let expected = "새 매\tmain\t/a b\n새 매\t-\t/c\n새 매\tmissing\t/d";
        assert_eq!(list(&[project]), expected);
    }
}
