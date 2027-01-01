pub(crate) mod agents;
mod mcp;

use crate::daemon::now;
use crate::link::{Caller, Trouble, Wire};
use crate::{Error, daemon, terminal};
use agents::Errand;
use kestrel_base::{id::Id, time::DateTime};
use kestrel_proto::{
    Call, Mode, Overview, Project, Refusal, Reply, Source, Space, Stage, Status, Terminal, is_path,
};
use std::ffi::{OsStr, OsString};
use std::fs::canonicalize;
use std::io::{Write, stdout};
use std::path::{Path, PathBuf, absolute};
use std::process::ExitCode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Mcp,
    Daemon,
    Status,
    Stop,
    Terminal(Id),
    Agent(Errand),
    Task(Task),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Task {
    Projects,
    Schedules(OsString),
    Pause(String),
    Terminals(OsString),
    Add(OsString),
    Remove(OsString),
    Rename(String, OsString),
    Clone(String, OsString),
    Branches(OsString),
    Space(Source, OsString),
    Archive(OsString, bool),
    Open(OsString, Option<String>),
    Show(u64, OsString),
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
        schedules,
        ..
    } = status;
    format!(
        "running  pid {pid}  up {up}  windows {windows}  projects {projects}  schedules {schedules}  role {role}"
    )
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

fn stage(terminal: &Terminal) -> &'static str {
    match terminal.stage() {
        Stage::Opening => "opening",
        Stage::Running => "running",
        Stage::Open => "open",
        Stage::Closed => "closed",
    }
}

fn terminals<'a>(
    seen: &'a Overview,
    project: &'a Project,
) -> impl Iterator<Item = (&'a Space, &'a Terminal)> {
    seen.terminals.iter().filter_map(|terminal| {
        let mut spaces = project.spaces.iter();
        let space = spaces.find(|space| space.id == terminal.space)?;
        Some((space, terminal))
    })
}

fn describe_terminals(seen: &Overview, project: &Project) -> String {
    let lines = terminals(seen, project).map(|(space, terminal)| {
        let code = match terminal.ended.map(|ending| ending.code) {
            None => "-".to_owned(),
            Some(None) => "?".to_owned(),
            Some(Some(code)) => code.to_string(),
        };
        let (number, stage) = (terminal.number, stage(terminal));
        let command = terminal.command.as_deref().unwrap_or("-");
        format!("{number}\t{stage}\t{code}\t{}\t{command}", space.name)
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn whole(folder: &OsStr) -> Result<PathBuf, Error> {
    let path = canonicalize(folder).or_else(|_| absolute(folder));
    path.map_err(|_| Error::Refused(Refusal::Unusable))
}

fn written(folder: &OsStr) -> Result<String, Error> {
    let path = absolute(folder).ok();
    let path = path.and_then(|path| path.into_os_string().into_string().ok());
    let path = path.filter(|path| is_path(path));
    path.ok_or(Error::Refused(Refusal::Unusable))
}

fn place<'a>(
    seen: &'a Overview,
    folder: &OsStr,
    archived: bool,
) -> Result<(&'a Project, &'a Space), Error> {
    let folder = whole(folder)?;
    let spaces = seen.projects.iter().flat_map(|project| {
        let spaces = project.spaces.iter();
        spaces.map(move |space| (project, space))
    });
    let holding =
        spaces.filter(|(_, one)| one.archived == archived && folder.starts_with(&one.path));
    let nearest = holding.max_by_key(|(_, space)| space.path.len());
    nearest.ok_or(Error::Refused(Refusal::Missing))
}

fn registered(seen: &Overview, folder: &OsStr) -> Result<Id, Error> {
    let folder = whole(folder)?;
    let is_first = |project: &&Project| {
        let first = project.spaces.first();
        first.is_some_and(|space| Path::new(&space.path) == folder)
    };
    let project = seen.projects.iter().find(is_first);
    let project = project.ok_or(Error::Refused(Refusal::Missing))?;
    Ok(project.id)
}

fn overview(wire: &mut Wire) -> Result<Overview, Error> {
    match wire.ask(Call::Watch).map_err(trouble)? {
        Reply::Overview(overview) => Ok(overview),
        _ => Err(trouble(Trouble::Broken)),
    }
}

fn schedules(seen: &Overview, project: &Project) -> String {
    use kestrel_proto::Target;
    let blank = || "-".to_owned();
    let time = |at: Option<u64>| {
        let time = DateTime::local((at? / 1_000).cast_signed(), 0).ok()?;
        Some(format!("{} {:02}:{:02}", time.date, time.hour, time.minute))
    };
    let rows = seen.schedules.iter().filter_map(|s| {
        let (kind, space, target) = match s.target {
            Target::Space { space, .. } => ("schedule", space, space),
            Target::Agent { agent } => (
                "heartbeat",
                seen.agents.iter().find(|a| a.id == agent)?.space,
                agent,
            ),
        };
        project.spaces.iter().find(|p| p.id == space)?;
        Some(
            [
                agents::short(s.id),
                kind.into(),
                s.state.name().into(),
                s.cadence.label(),
                time(s.next_at).unwrap_or_else(blank),
                format!(
                    "{}/{}",
                    s.runs,
                    s.max_runs.map_or_else(blank, |n| n.to_string())
                ),
                time(s.expires_at).unwrap_or_else(blank),
                agents::short(target),
                s.name.clone(),
            ]
            .join("\t"),
        )
    });
    rows.collect::<Vec<_>>().join("\n")
}

fn describe_new(seen: &Overview, id: Id) -> String {
    let mut terminals = seen.terminals.iter();
    if let Some(terminal) = terminals.find(|terminal| terminal.id == id) {
        return terminal.number.to_string();
    }
    let space = seen.projects.iter().find_map(|project| {
        let mut spaces = project.spaces.iter();
        spaces.find(|space| project.id == id || space.id == id)
    });
    space.map(|space| space.path.clone()).unwrap_or_default()
}

pub(crate) fn perform(wire: &mut Wire, task: Task) -> Result<String, Error> {
    let seen = overview(wire)?;
    let at = |folder: &OsStr| place(&seen, folder, false);
    let adds = matches!(task, Task::Add(_));
    let call = match task {
        Task::Schedules(folder) => return Ok(schedules(&seen, at(&folder)?.0)),
        Task::Pause(ending) => {
            let mut found = seen
                .schedules
                .iter()
                .filter(|s| s.id.to_string().ends_with(&ending));
            let id = found.next().ok_or(Error::Refused(Refusal::Missing))?.id;
            if found.next().is_some() {
                return Err(Error::Usage("more than one schedule ends like that"));
            }
            Call::ScheduleSet { id, active: false }
        }
        Task::Projects => return Ok(list(&seen.projects)),
        Task::Terminals(folder) => return Ok(describe_terminals(&seen, at(&folder)?.0)),
        Task::Add(folder) => Call::Add {
            path: written(&folder)?,
        },
        Task::Remove(folder) => Call::Remove {
            id: registered(&seen, &folder)?,
        },
        Task::Rename(name, folder) => Call::Rename {
            id: at(&folder)?.0.id,
            name,
        },
        Task::Clone(repository, folder) => Call::Clone {
            repository,
            path: written(&folder)?,
        },
        Task::Branches(folder) => Call::Branches {
            project: at(&folder)?.0.id,
        },
        Task::Space(source, folder) => Call::Make {
            project: at(&folder)?.0.id,
            source,
        },
        Task::Archive(folder, archived) => Call::Archive {
            id: place(&seen, &folder, !archived)?.1.id,
            archived,
        },
        Task::Open(folder, command) => Call::Open {
            space: at(&folder)?.1.id,
            command,
        },
        Task::Show(number, folder) => {
            let mut own = terminals(&seen, at(&folder)?.0);
            let wanted = own.find(|(_, terminal)| terminal.number == number);
            let (_, wanted) = wanted.ok_or(Error::Refused(Refusal::Missing))?;
            Call::Show { id: wanted.id }
        }
    };
    let new = match wire.ask_patiently(call) {
        Ok(Reply::Added(id)) => id,
        Err(Trouble::Refused(Refusal::Taken(id))) if adds => id,
        Ok(Reply::Branches(names)) => return Ok(names.join("\n")),
        Ok(_) => return Ok(String::new()),
        Err(other) => return Err(trouble(other)),
    };
    Ok(describe_new(&overview(wire)?, new))
}

pub(crate) fn run(command: Command, home: &Path) -> Result<ExitCode, Error> {
    let caller = Caller::new(home.to_owned());
    match command {
        Command::Mcp => mcp::run(home)?,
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
        Command::Terminal(id) => {
            let _ = terminal::run(home, id);
            return Err(Error::Daemon("cannot start a shell"));
        }
        Command::Agent(errand) => {
            let mut wire = caller.join(Mode::Command).map_err(trouble)?;
            let code = agents::perform(&mut wire, errand, &mut stdout().lock())?;
            return Ok(ExitCode::from(code));
        }
        Command::Task(task) => {
            let mut wire = caller.join(Mode::Command).map_err(trouble)?;
            let told = perform(&mut wire, task)?;
            if !told.is_empty() {
                print(&told)?;
            }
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
