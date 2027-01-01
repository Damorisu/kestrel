use crate::Error;
use crate::cli::agents::{Errand, Order};
use crate::cli::{Command, Task};
use kestrel_base::id::Id;
use kestrel_macos::{MAX_PNG_PIXELS, MAX_PNG_SIDE, MIN_PNG_SIDE};
use kestrel_proto::{
    Manner, Provider, Source, clean_branch, clean_command, clean_instruction, clean_name,
    clean_repository, is_model, split_title,
};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;

const DEFAULT_RENDER_WIDTH: u32 = 1440;
const DEFAULT_RENDER_HEIGHT: u32 = 900;
const DEFAULT_RENDER_SCALE: u8 = 1;
const COMMAND: &str = "unknown command or wrong arguments; see kestrel --help";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Shell,
    Palette,
    Note,
    Edit,
    Search,
    Tasks,
    Organized,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Theme {
    Light,
    Dark,
}

impl Theme {
    pub(crate) const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowSpec {
    pub(crate) demo: bool,
    pub(crate) view: View,
    pub(crate) theme: Option<Theme>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RenderSpec {
    pub(crate) path: OsString,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) scale: u8,
    pub(crate) demo: bool,
    pub(crate) view: View,
    pub(crate) theme: Theme,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AccessSpec {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) view: View,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Options {
    Help,
    Version,
    Command(Command),
    Window(WindowSpec),
    Render(RenderSpec),
    Access(AccessSpec),
}

pub(crate) fn parse(args: &[OsString]) -> Result<Options, Error> {
    if let [only] = args {
        if only == "--help" {
            return Ok(Options::Help);
        }
        if only == "--version" {
            return Ok(Options::Version);
        }
    }
    if let Some(command) = parse_command(args) {
        return command.map(Options::Command);
    }

    let mut render: Option<OsString> = None;
    let mut size: Option<(u32, u32)> = None;
    let mut scale: Option<u8> = None;
    let mut demo = false;
    let mut access = false;
    let mut view: Option<View> = None;
    let mut theme: Option<Theme> = None;

    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let key = ascii_str(arg, "unknown option")?;
        match key {
            "--render" => {
                set_once(&mut render, validate_render_path(next_value(&mut iter)?)?)?;
            }
            "--size" => {
                set_once(&mut size, parse_size(next_value(&mut iter)?)?)?;
            }
            "--scale" => {
                set_once(&mut scale, parse_scale(next_value(&mut iter)?)?)?;
            }
            "--demo" => {
                if demo {
                    return Err(Error::Usage("duplicate option"));
                }
                demo = true;
            }
            "--access" => {
                if access {
                    return Err(Error::Usage("duplicate option"));
                }
                access = true;
            }
            "--view" => {
                set_once(&mut view, parse_view(next_value(&mut iter)?)?)?;
            }
            "--theme" => {
                set_once(&mut theme, parse_theme(next_value(&mut iter)?)?)?;
            }
            _ => return Err(Error::Usage("unknown option")),
        }
    }

    let view = view.unwrap_or(View::Shell);
    if access {
        if !demo || render.is_some() || scale.is_some() || theme.is_some() {
            return Err(Error::Usage("access requires demo"));
        }
        let (width, height) = size.unwrap_or((DEFAULT_RENDER_WIDTH, DEFAULT_RENDER_HEIGHT));
        return Ok(Options::Access(AccessSpec {
            width,
            height,
            view,
        }));
    }
    match render {
        Some(path) => {
            let (width, height) = size.unwrap_or((DEFAULT_RENDER_WIDTH, DEFAULT_RENDER_HEIGHT));
            let scale = scale.unwrap_or(DEFAULT_RENDER_SCALE);
            check_pixels(width, height, scale)?;
            Ok(Options::Render(RenderSpec {
                path,
                width,
                height,
                scale,
                demo,
                view,
                theme: theme.unwrap_or(Theme::Light),
            }))
        }
        None => {
            if size.is_some() || scale.is_some() {
                return Err(Error::Usage("render-only option"));
            }
            Ok(Options::Window(WindowSpec { demo, view, theme }))
        }
    }
}

fn parse_command(args: &[OsString]) -> Option<Result<Command, Error>> {
    let (word, rest) = args.split_first()?;
    let word = word.to_str().filter(|word| !word.starts_with('-'))?;
    Some(command(word, rest).ok_or(Error::Usage(COMMAND)))
}

fn command(word: &str, rest: &[OsString]) -> Option<Command> {
    match (word, rest) {
        ("mcp", []) => Some(Command::Mcp),
        ("daemon", []) => Some(Command::Daemon),
        ("status", []) => Some(Command::Status),
        ("stop", []) => Some(Command::Stop),
        ("terminal", [id]) => Id::parse(id.to_str()?).ok().map(Command::Terminal),
        _ => {
            let errand = errand(word, rest).map(Command::Agent);
            errand.or_else(|| task(word, rest).map(Command::Task))
        }
    }
}

fn errand(word: &str, rest: &[OsString]) -> Option<Errand> {
    Some(match (word, rest) {
        ("run", _) => {
            let (order, rest) = order(rest)?;
            Errand::Run(order, folder(rest)?)
        }
        ("profiles", []) => Errand::Profiles,
        ("agents", _) => Errand::List(folder(rest)?),
        ("send", [agent, text]) => {
            let text = clean_instruction(text.to_str()?)?;
            Errand::Send(ending(agent)?, text.to_owned())
        }
        ("logs", [agent]) => Errand::Logs(ending(agent)?, false),
        ("logs", [agent, follow]) if follow == "--follow" => Errand::Logs(ending(agent)?, true),
        ("halt", [agent]) => Errand::Halt(ending(agent)?),
        ("wait", [agent]) => Errand::Wait(ending(agent)?),
        ("inspect", [agent]) => Errand::Inspect(ending(agent)?),
        ("archive", [agent]) => Errand::Shelve(ending(agent)?, true),
        ("restore", [agent]) => Errand::Shelve(ending(agent)?, false),
        ("describe", [agent, written]) => {
            let (title, labels) = split_title(written.to_str()?)?;
            Errand::Describe(ending(agent)?, title, labels)
        }
        _ => return None,
    })
}

fn ending(agent: &OsStr) -> Option<String> {
    let agent = agent.to_str()?;
    let plain = agent.bytes().all(|b| b.is_ascii_alphanumeric());
    let fits = plain && (4..=26).contains(&agent.len());
    fits.then(|| agent.to_ascii_uppercase())
}

fn order(mut rest: &[OsString]) -> Option<(Order, &[OsString])> {
    let (mut profile, mut provider, mut model) = (None, None, None);
    let (mut manner, mut cap) = (None, None);
    let text = loop {
        let (word, after) = first(rest)?;
        rest = after;
        if !word.starts_with("--") {
            break word;
        }
        let alone = match word {
            "--no-cap" => set_once(&mut cap, None),
            "--ask" => set_once(&mut manner, Manner::Asks),
            "--read-only" => set_once(&mut manner, Manner::Reads),
            _ => Err(Error::Usage(COMMAND)),
        };
        if alone.is_ok() {
            continue;
        }
        let (value, after) = first(rest)?;
        rest = after;
        match word {
            "--profile" => set_once(&mut profile, clean_name(value)?.to_owned()).ok()?,
            "--tool" => {
                let mut known = Provider::ALL.into_iter();
                let known = known.find(|known| known.name() == value)?;
                set_once(&mut provider, known).ok()?;
            }
            "--model" if is_model(value) => set_once(&mut model, value.to_owned()).ok()?,
            "--cap" => set_once(&mut cap, Some(u64::from(count(value)?))).ok()?,
            "--" => break value,
            _ => return None,
        }
    };
    let text = clean_instruction(text)?.to_owned();
    let order = Order {
        text,
        profile,
        provider,
        model,
        manner,
        cap,
    };
    Some((order, rest))
}

fn task(word: &str, rest: &[OsString]) -> Option<Task> {
    Some(match word {
        "schedules" => Task::Schedules(folder(rest)?),
        "schedule" => {
            let [action, id] = rest else { return None };
            if action != "pause" {
                return None;
            }
            Task::Pause(ending(id)?)
        }
        "projects" if rest.is_empty() => Task::Projects,
        "add" => Task::Add(rest.first().and(folder(rest))?),
        "remove" => Task::Remove(rest.first().and(folder(rest))?),
        "rename" => {
            let (name, rest) = first(rest)?;
            Task::Rename(clean_name(name)?.to_owned(), folder(rest)?)
        }
        "clone" => {
            let (repository, rest) = first(rest)?;
            Task::Clone(clean_repository(repository)?, folder(rest)?)
        }
        "branches" => Task::Branches(folder(rest)?),
        "space" => {
            let (word, rest) = first(rest)?;
            match word {
                "--new" => {
                    let (name, rest) = first(rest)?;
                    Task::Space(Source::New(clean_branch(name)?.to_owned()), folder(rest)?)
                }
                "--pr" => {
                    let (pull, rest) = first(rest)?;
                    Task::Space(Source::Pull(count(pull)?), folder(rest)?)
                }
                "--archive" => Task::Archive(folder(rest)?, true),
                "--restore" => Task::Archive(folder(rest)?, false),
                name => Task::Space(
                    Source::Branch(clean_branch(name)?.to_owned()),
                    folder(rest)?,
                ),
            }
        }
        "terminals" => Task::Terminals(folder(rest)?),
        "open" => match rest {
            [place, command] => {
                let command = clean_command(command.to_str()?)?;
                Task::Open(
                    folder(std::slice::from_ref(place))?,
                    Some(command.to_owned()),
                )
            }
            _ => Task::Open(folder(rest)?, None),
        },
        "show" => {
            let (number, rest) = first(rest)?;
            Task::Show(u64::from(count(number)?), folder(rest)?)
        }
        _ => return None,
    })
}

fn first(words: &[OsString]) -> Option<(&str, &[OsString])> {
    let (word, rest) = words.split_first()?;
    Some((word.to_str()?, rest))
}

fn folder(words: &[OsString]) -> Option<OsString> {
    match words {
        [] => Some(".".into()),
        [folder] if !folder.is_empty() => Some(folder.clone()),
        _ => None,
    }
}

fn count(text: &str) -> Option<u32> {
    let plain = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let count = plain.then(|| text.parse().ok())?;
    count.filter(|count| *count > 0)
}

fn next_value<'a>(iter: &mut std::slice::Iter<'a, OsString>) -> Result<&'a OsStr, Error> {
    iter.next()
        .map(OsString::as_os_str)
        .ok_or(Error::Usage("missing value"))
}

fn set_once<T>(slot: &mut Option<T>, value: T) -> Result<(), Error> {
    if slot.is_some() {
        return Err(Error::Usage("duplicate option"));
    }
    *slot = Some(value);
    Ok(())
}

fn ascii_str<'a>(raw: &'a OsStr, kind: &'static str) -> Result<&'a str, Error> {
    raw.to_str()
        .filter(|text| text.is_ascii())
        .ok_or(Error::Usage(kind))
}

fn validate_render_path(raw: &OsStr) -> Result<OsString, Error> {
    let bytes = raw.as_bytes();
    let name = bytes.rsplit(|&b| b == b'/').next();
    let stem = name.and_then(|name| name.strip_suffix(b".png"));
    if bytes.contains(&0) || stem.is_none_or(<[u8]>::is_empty) {
        return Err(Error::Usage("output path"));
    }
    Ok(raw.to_os_string())
}

fn parse_size(raw: &OsStr) -> Result<(u32, u32), Error> {
    let text = ascii_str(raw, "size")?;
    let (width, height) = text.split_once('x').ok_or(Error::Usage("size"))?;
    Ok((parse_side(width)?, parse_side(height)?))
}

fn parse_side(text: &str) -> Result<u32, Error> {
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Usage("size"));
    }
    text.parse()
        .ok()
        .filter(|side| (MIN_PNG_SIDE..=MAX_PNG_SIDE).contains(side))
        .ok_or(Error::Usage("size"))
}

fn parse_scale(raw: &OsStr) -> Result<u8, Error> {
    match ascii_str(raw, "scale")? {
        "1" => Ok(1),
        "2" => Ok(2),
        _ => Err(Error::Usage("scale")),
    }
}

fn parse_view(raw: &OsStr) -> Result<View, Error> {
    match ascii_str(raw, "view")? {
        "shell" => Ok(View::Shell),
        "palette" => Ok(View::Palette),
        "note" => Ok(View::Note),
        "edit" => Ok(View::Edit),
        "agent" => Ok(View::Agent),
        "search" => Ok(View::Search),
        "tasks" => Ok(View::Tasks),
        "organized" => Ok(View::Organized),
        _ => Err(Error::Usage("view")),
    }
}

fn parse_theme(raw: &OsStr) -> Result<Theme, Error> {
    match ascii_str(raw, "theme")? {
        "light" => Ok(Theme::Light),
        "dark" => Ok(Theme::Dark),
        _ => Err(Error::Usage("theme")),
    }
}

fn check_pixels(width: u32, height: u32, scale: u8) -> Result<(), Error> {
    let pixels = u64::from(width) * u64::from(height) * u64::from(scale).pow(2);
    if pixels > MAX_PNG_PIXELS as u64 {
        return Err(Error::Usage("pixel limit"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn defaults_and_standalone_help_version() {
        assert_eq!(
            parse(&args(&[])),
            Ok(Options::Window(WindowSpec {
                demo: false,
                view: View::Shell,
                theme: None,
            }))
        );
        assert_eq!(
            parse(&args(&["--demo", "--view", "palette", "--theme", "dark"])),
            Ok(Options::Window(WindowSpec {
                demo: true,
                view: View::Palette,
                theme: Some(Theme::Dark),
            }))
        );
        assert_eq!(
            parse(&args(&["--render", "out.png"])),
            Ok(Options::Render(RenderSpec {
                path: OsString::from("out.png"),
                width: 1440,
                height: 900,
                scale: 1,
                demo: false,
                view: View::Shell,
                theme: Theme::Light,
            }))
        );
        assert_eq!(parse(&args(&["--help"])), Ok(Options::Help));
        assert_eq!(parse(&args(&["--version"])), Ok(Options::Version));
        for bad in [
            &["--help", "--version"][..],
            &["--help", "--demo"][..],
            &["--demo", "--help"][..],
            &["--version", "--demo"][..],
            &["--render", "out.png", "--help"][..],
            &["--help", "--help"][..],
        ] {
            assert!(matches!(parse(&args(bad)), Err(Error::Usage(_))), "{bad:?}");
        }
    }

    #[test]
    fn a_command_stands_alone_as_the_first_word() {
        const TERMINAL: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
        let terminal = Id::parse(TERMINAL).unwrap();
        for (list, command) in [
            (&["mcp"][..], Command::Mcp),
            (&["daemon"][..], Command::Daemon),
            (&["status"][..], Command::Status),
            (&["stop"][..], Command::Stop),
            (&["terminal", TERMINAL][..], Command::Terminal(terminal)),
        ] {
            assert_eq!(parse(&args(list)), Ok(Options::Command(command)));
        }
        for bad in [
            &["daemon", "status"][..],
            &["status", "--demo"][..],
            &["--demo", "status"][..],
            &["Status"][..],
            &["terminal", "x"][..],
            &["terminal"][..],
            &["", "a"][..],
        ] {
            assert!(matches!(parse(&args(bad)), Err(Error::Usage(_))), "{bad:?}");
        }
    }

    #[test]
    fn an_errand_names_an_agent_or_what_to_do() {
        let order = |provider, model: Option<&str>, cap| Order {
            text: "고쳐 줘".to_owned(),
            provider,
            model: model.map(str::to_owned),
            cap,
            ..Order::default()
        };
        let name = || "WDR1C".to_owned();
        let whole = [
            "--tool",
            "agy",
            "--model",
            "m-1",
            "--cap",
            "9",
            "고쳐 줘",
            "a b",
        ];
        let chosen = order(Some(Provider::Agy), Some("m-1"), Some(Some(9)));
        let known = |profile: &str, manner| Order {
            profile: Some(profile.to_owned()),
            manner: Some(manner),
            ..order(None, None, None)
        };
        for (list, errand) in [
            (
                &["run", "고쳐 줘"][..],
                Errand::Run(order(None, None, None), ".".into()),
            ),
            (
                &[&["run"][..], &whole].concat(),
                Errand::Run(chosen, "a b".into()),
            ),
            (
                &["run", "--no-cap", "--", "고쳐 줘"][..],
                Errand::Run(order(None, None, Some(None)), ".".into()),
            ),
            (
                &["run", "--profile", "--ask", "--ask", "고쳐 줘"][..],
                Errand::Run(known("--ask", Manner::Asks), ".".into()),
            ),
            (
                &["run", "--read-only", "--profile", "검토", "고쳐 줘"][..],
                Errand::Run(known("검토", Manner::Reads), ".".into()),
            ),
            (&["profiles"][..], Errand::Profiles),
            (&["agents"][..], Errand::List(".".into())),
            (
                &["send", "wdr1c", "--또"][..],
                Errand::Send(name(), "--또".to_owned()),
            ),
            (&["halt", "WDR1C"][..], Errand::Halt(name())),
            (&["wait", "wdr1c"][..], Errand::Wait(name())),
            (&["logs", "wdr1c"][..], Errand::Logs(name(), false)),
            (
                &["logs", "wdr1c", "--follow"][..],
                Errand::Logs(name(), true),
            ),
            (&["inspect", "wdr1c"][..], Errand::Inspect(name())),
            (&["archive", "wdr1c"][..], Errand::Shelve(name(), true)),
            (&["restore", "wdr1c"][..], Errand::Shelve(name(), false)),
            (
                &["describe", "wdr1c", " 새 이름 #글"][..],
                Errand::Describe(name(), "새 이름".to_owned(), vec!["글".to_owned()]),
            ),
        ] {
            let parsed = parse(&args(list));
            let expected = Options::Command(Command::Agent(errand));
            assert_eq!(parsed, Ok(expected), "{list:?}");
        }
        for bad in [
            &["run"][..],
            &["run", " "][..],
            &["run", "--또"][..],
            &["run", "--tool", "없음", "일"][..],
            &["run", "--tool", "command", "일"][..],
            &["run", "--read-only", "--ask", "일"][..],
            &["run", "--read-only", "--read-only", "일"][..],
            &["run", "--profile", "a", "--profile", "b", "일"][..],
            &["run", "--profile", "a\u{1b}", "일"][..],
            &["run", "--profile"][..],
            &["profiles", "."][..],
            &["run", "--tool", "agy", "--tool", "agy", "일"][..],
            &["run", "--cap", "0", "일"][..],
            &["run", "--cap", "9", "--no-cap", "일"][..],
            &["run", "--model", "a b", "일"][..],
            &["run", "일", "a", "b"][..],
            &["send", "wdr1c"][..],
            &["send", "wdr1c", "\u{1b}"][..],
            &["halt"][..],
            &["halt", "r1c"][..],
            &["halt", "../wdr1c"][..],
            &["logs", "wdr1c", "--all"][..],
            &["describe", "wdr1c"][..],
            &["describe", "wdr1c", " "][..],
            &["describe", "wdr1c", "이름 #1 #2 #3 #4 #5 #6"][..],
            &["delete", "wdr1c"][..],
            &["allow", "wdr1c"][..],
            &["cap", "wdr1c", "9"][..],
        ] {
            assert!(matches!(parse(&args(bad)), Err(Error::Usage(_))), "{bad:?}");
        }
    }

    #[test]
    fn a_task_names_what_to_do_and_then_a_folder() {
        let here = || OsString::from(".");
        let there = || OsString::from("a b");
        let new = |name: &str| Source::New(name.to_owned());
        let old = |name: &str| Source::Branch(name.to_owned());
        for (list, task) in [
            (&["projects"][..], Task::Projects),
            (&["schedules"][..], Task::Schedules(here())),
            (&["schedules", "a b"][..], Task::Schedules(there())),
            (
                &["schedule", "pause", "abcd"][..],
                Task::Pause("ABCD".into()),
            ),
            (&["add", "."][..], Task::Add(here())),
            (&["add", "--demo"][..], Task::Add("--demo".into())),
            (&["remove", "a b"][..], Task::Remove(there())),
            (
                &["rename", " 새 매 "][..],
                Task::Rename("새 매".to_owned(), here()),
            ),
            (
                &["rename", "매", "a b"][..],
                Task::Rename("매".to_owned(), there()),
            ),
            (
                &["clone", "o/r"][..],
                Task::Clone("https://github.com/o/r.git".to_owned(), here()),
            ),
            (
                &["clone", "git@github.com:o/r", "a b"][..],
                Task::Clone("git@github.com:o/r.git".to_owned(), there()),
            ),
            (&["branches"][..], Task::Branches(here())),
            (&["branches", "a b"][..], Task::Branches(there())),
            (&["space", "feat/x"][..], Task::Space(old("feat/x"), here())),
            (&["space", "x", "a b"][..], Task::Space(old("x"), there())),
            (
                &["space", "--new", "x", "a b"][..],
                Task::Space(new("x"), there()),
            ),
            (
                &["space", "--pr", "12"][..],
                Task::Space(Source::Pull(12), here()),
            ),
            (&["space", "--archive"][..], Task::Archive(here(), true)),
            (
                &["space", "--restore", "a b"][..],
                Task::Archive(there(), false),
            ),
            (&["terminals"][..], Task::Terminals(here())),
            (&["open"][..], Task::Open(here(), None)),
            (&["open", "a b"][..], Task::Open(there(), None)),
            (
                &["open", "a b", " ls -l "][..],
                Task::Open(there(), Some("ls -l".to_owned())),
            ),
            (&["show", "3"][..], Task::Show(3, here())),
            (&["show", "3", "a b"][..], Task::Show(3, there())),
        ] {
            let parsed = parse(&args(list));
            assert_eq!(
                parsed,
                Ok(Options::Command(Command::Task(task))),
                "{list:?}"
            );
        }
        for bad in [
            &["projects", "."][..],
            &["schedule", "pause", "abc"][..],
            &["schedule", "delete", "abcd"][..],
            &["schedule", "resume", "abcd"][..],
            &["schedules", "a", "b"][..],
            &["add"][..],
            &["add", ""][..],
            &["add", "a", "b"][..],
            &["remove"][..],
            &["remove", ""][..],
            &["rename"][..],
            &["rename", " "][..],
            &["rename", "줄\n바꿈"][..],
            &["clone"][..],
            &["clone", "https://example.com/o/r"][..],
            &["clone", "--upload-pack=x"][..],
            &["branches", "a", "b"][..],
            &["space"][..],
            &["space", "--new"][..],
            &["space", "--new", "a..b"][..],
            &["space", "-x"][..],
            &["space", "--pr", "0"][..],
            &["space", "--pr", "+1"][..],
            &["space", "--pr", ""][..],
            &["space", "--pr", "4294967296"][..],
            &["space", "--archive", "a", "b"][..],
            &["open", "a", ""][..],
            &["open", "a", "ls", "-l"][..],
            &["show"][..],
            &["show", "x"][..],
        ] {
            assert_eq!(parse(&args(bad)), Err(Error::Usage(COMMAND)), "{bad:?}");
        }
    }

    #[test]
    fn render_option_permutations_produce_identical_options() {
        let groups: [&[&str]; 6] = [
            &["--render", "nested/../shot.png"],
            &["--size", "960x600"],
            &["--scale", "2"],
            &["--demo"],
            &["--view", "palette"],
            &["--theme", "dark"],
        ];
        let expected = Options::Render(RenderSpec {
            path: OsString::from("nested/../shot.png"),
            width: 960,
            height: 600,
            scale: 2,
            demo: true,
            view: View::Palette,
            theme: Theme::Dark,
        });
        let mut order = [0usize, 1, 2, 3, 4, 5];
        let mut state = [0usize; 6];
        let mut count = 0usize;
        let check = |perm: &[usize; 6]| {
            let mut list = Vec::new();
            for &index in perm {
                list.extend(groups[index].iter().map(OsString::from));
            }
            assert_eq!(parse(&list), Ok(expected.clone()), "order={perm:?}");
        };
        check(&order);
        count += 1;
        let mut i = 0;
        while i < order.len() {
            if state[i] < i {
                if i % 2 == 0 {
                    order.swap(0, i);
                } else {
                    order.swap(state[i], i);
                }
                check(&order);
                count += 1;
                state[i] += 1;
                i = 0;
            } else {
                state[i] = 0;
                i += 1;
            }
        }
        assert_eq!(count, 720);
    }

    #[test]
    fn size_and_pixel_boundaries_are_enforced_in_parser() {
        for (size_arg, scale_arg, ok) in [
            ("200x200", "1", true),
            ("200x200", "2", true),
            ("199x200", "1", false),
            ("200x199", "1", false),
            ("4096x4096", "1", true),
            ("4096x200", "1", true),
            ("200x4096", "1", true),
            ("4097x200", "1", false),
            ("200x4097", "1", false),
            ("4000x2500", "2", true),
            ("4000x2501", "2", false),
            ("2500x4000", "2", true),
            ("2501x4000", "2", false),
            ("4096x4096", "2", false),
            ("0x200", "1", false),
            ("+200x200", "1", false),
            ("-200x200", "1", false),
            ("200x+200", "1", false),
            (" 200x200", "1", false),
            ("200x200 ", "1", false),
            ("200X200", "1", false),
            ("200x200x1", "1", false),
            ("200", "1", false),
            ("x200", "1", false),
            ("200x", "1", false),
            ("99999999999999999999x200", "1", false),
            ("200x4294967296", "1", false),
        ] {
            let parsed = parse(&args(&[
                "--render", "a.png", "--size", size_arg, "--scale", scale_arg,
            ]));
            assert_eq!(parsed.is_ok(), ok, "{size_arg}@{scale_arg}");
            if !ok {
                assert!(matches!(parsed, Err(Error::Usage(_))));
            }
        }
    }

    #[test]
    fn duplicates_missing_values_render_only_and_invalid_values_are_rejected() {
        for bad in [
            &["--render"][..],
            &["--size"][..],
            &["--scale"][..],
            &["--view"][..],
            &["--theme"][..],
            &["--size", "960x600"][..],
            &["--scale", "1"][..],
            &["--scale", "2", "--demo"][..],
            &["--render", "a.png", "--render", "b.png"][..],
            &[
                "--render", "a.png", "--size", "200x200", "--size", "300x300",
            ][..],
            &["--render", "a.png", "--scale", "1", "--scale", "2"][..],
            &["--demo", "--demo"][..],
            &["--view", "shell", "--view", "shell"][..],
            &["--theme", "light", "--theme", "dark"][..],
            &["--view", "probe"][..],
            &["--view", "unknown"][..],
            &["--view", "Shell"][..],
            &["--theme", "Light"][..],
            &["--theme", "DARK"][..],
            &["--theme", "system"][..],
            &["--render", "a.png", "--scale", "0"][..],
            &["--render", "a.png", "--scale", "3"][..],
            &["--render", "a.png", "--scale", "01"][..],
            &["--render", "a.png", "--scale", "+1"][..],
            &["--render", "a.png", "--scale", "1.0"][..],
            &["-NSApplicationCrashOnExceptions", "NO"][..],
            &["-psn_0_1"][..],
            &[""][..],
            &["shell.png"][..],
            &["--render=a.png"][..],
            &["--Version"][..],
            &["--"][..],
        ] {
            assert!(matches!(parse(&args(bad)), Err(Error::Usage(_))), "{bad:?}");
        }
    }

    #[test]
    fn render_path_raw_byte_validation_and_non_utf8_rejection() {
        let non_utf8_png = OsString::from_vec(b"dir\xff/\xfe.png".to_vec());
        let parsed = parse(&[OsString::from("--render"), non_utf8_png.clone()]);
        assert_eq!(
            parsed,
            Ok(Options::Render(RenderSpec {
                path: non_utf8_png,
                width: 1440,
                height: 900,
                scale: 1,
                demo: false,
                view: View::Shell,
                theme: Theme::Light,
            }))
        );
        for good in [
            "a.png",
            "/a.png",
            "dir/a.png",
            "../a.png",
            "link/../한글.png",
            ".a.png",
            "..png",
        ] {
            assert!(
                parse(&args(&["--render", good])).is_ok(),
                "expected ok for {good}"
            );
        }
        for bad_bytes in [
            b"".as_slice(),
            b"/",
            b".",
            b"..",
            b".png",
            b"a/.png",
            b"a.PNG",
            b"a.Png",
            b"a.png/",
            b"a/b/",
            b"a/.",
            b"a/..",
            b"a\0.png",
            b"\0/a.png",
            b"dir\xff/a.PNG",
            b"\xff",
        ] {
            let parsed = parse(&[
                OsString::from("--render"),
                OsString::from_vec(bad_bytes.to_vec()),
            ]);
            assert!(
                matches!(parsed, Err(Error::Usage(_))),
                "expected err for {bad_bytes:?}"
            );
        }
        let raw_bad = OsString::from_vec(vec![0xff]);
        for list in [
            vec![raw_bad.clone()],
            vec![OsString::from("--theme"), raw_bad.clone()],
            vec![OsString::from("--view"), raw_bad.clone()],
            vec![
                OsString::from("--render"),
                OsString::from("a.png"),
                OsString::from("--scale"),
                raw_bad.clone(),
            ],
            vec![
                OsString::from("--render"),
                OsString::from("a.png"),
                OsString::from("--size"),
                raw_bad,
            ],
        ] {
            assert!(matches!(parse(&list), Err(Error::Usage(_))), "{list:?}");
        }
    }

    #[test]
    fn access_flag_requires_demo_and_rejects_render_options() {
        assert_eq!(
            parse(&args(&["--demo", "--view", "note", "--access"])),
            Ok(Options::Access(AccessSpec {
                width: 1440,
                height: 900,
                view: View::Note,
            }))
        );
        assert_eq!(
            parse(&args(&["--demo", "--access", "--size", "960x600"])),
            Ok(Options::Access(AccessSpec {
                width: 960,
                height: 600,
                view: View::Shell,
            }))
        );
        for bad in [
            &["--access"][..],
            &["--demo", "--access", "--access"][..],
            &["--demo", "--access", "--render", "a.png"][..],
            &["--demo", "--access", "--scale", "2"][..],
            &["--demo", "--access", "--theme", "dark"][..],
        ] {
            assert!(matches!(parse(&args(bad)), Err(Error::Usage(_))), "{bad:?}");
        }
    }
}
