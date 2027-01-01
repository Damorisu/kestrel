mod args;
mod cli;
mod daemon;
mod launch;
mod link;
mod note;
mod output;
mod page;
mod reason;
mod shell;
mod state;
mod talk;
mod terminal;
mod turn;

use args::{AccessSpec, Options, RenderSpec, Theme, View, WindowSpec};
use kestrel_macos::{Client, CoreMeasure, Renderer, WindowOptions};
use kestrel_proto::Refusal;
use kestrel_ui::Size;
use shell::Shell;
use std::ffi::OsString;
use std::fmt;
use std::io::Write;
use std::process::ExitCode;

const USAGE: &str = "\
usage: kestrel <command>\n\
\x20        daemon | status | stop | mcp\n\
\x20        projects | add <folder> | remove <folder> | rename <name> [folder]\n\
\x20        clone <owner/name> [folder] | branches [folder]\n\
\x20        space [--new] <branch> [folder] | space --pr <number> [folder]\n\
\x20        space --archive [folder] | space --restore [folder]\n\
\x20        terminals [folder] | open [folder [command]] | show <number> [folder]\n\
\x20        run [--profile <name>] [--tool claude|agy|codex] [--model <name>] [--ask | --read-only]\n\
\x20            [--cap <tokens> | --no-cap] <text> [folder]\n\
\x20        profiles\n\
\x20        schedules [folder] | schedule pause <number>\n\
\x20        agents [folder] | send <agent> <text> | halt <agent> | wait <agent>\n\
\x20        logs <agent> [--follow] | inspect <agent> | archive <agent> | restore <agent>\n\
\x20        describe <agent> <title [#label]...>\n\
\x20      kestrel [--version | --help] [--render <file.png> [--size WxH] [--scale 1|2]] [--demo] [--view shell|palette|note|edit|search|tasks|organized|agent] [--theme light|dark]";
const WINDOW_INITIAL_WIDTH: f64 = 1440.0;
const WINDOW_INITIAL_HEIGHT: f64 = 900.0;
const WINDOW_MIN_WIDTH: f64 = 960.0;
const WINDOW_MIN_HEIGHT: f64 = 600.0;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Usage(&'static str),
    Ui(kestrel_ui::Error),
    Backend(kestrel_macos::Error),
    Output(&'static str),
    Daemon(&'static str),
    Refused(Refusal),
    Unasked,
}

impl Error {
    const fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            _ => 1,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(kind) => write!(f, "usage: {kind}"),
            Self::Ui(err) => write!(f, "ui: {err}"),
            Self::Backend(err) => write!(f, "backend: {err}"),
            Self::Output(kind) => write!(f, "output: {kind}"),
            Self::Daemon(kind) => write!(f, "daemon: {kind}"),
            Self::Refused(why) => write!(f, "refused: {why}"),
            Self::Unasked => {
                write!(
                    f,
                    "refused: a command without approval runs only from the app window"
                )
            }
        }
    }
}

fn map_macos_error(err: kestrel_macos::Error) -> Error {
    match err {
        kestrel_macos::Error::Ui(ui) => Error::Ui(ui),
        other => Error::Backend(other),
    }
}

fn build_client(view: View, demo: bool) -> Result<Shell, Error> {
    let measure = CoreMeasure::new().map_err(map_macos_error)?;
    let mut shell = Shell::new(demo).map_err(Error::Ui)?;
    shell.present(view, &measure).map_err(Error::Ui)?;
    Ok(shell)
}

fn render_png(client: &dyn Client, size: Size, dark: bool, scale: u8) -> Result<Vec<u8>, Error> {
    let measure = CoreMeasure::new().map_err(map_macos_error)?;
    let list = client
        .frame(size, dark, &measure)
        .map_err(map_macos_error)?;
    let mut renderer = Renderer::new().map_err(map_macos_error)?;
    renderer.png(&list, scale).map_err(map_macos_error)
}

fn run_window(spec: WindowSpec) -> Result<(), Error> {
    let initial = Size::new(WINDOW_INITIAL_WIDTH, WINDOW_INITIAL_HEIGHT).map_err(Error::Ui)?;
    let min = Size::new(WINDOW_MIN_WIDTH, WINDOW_MIN_HEIGHT).map_err(Error::Ui)?;
    let mut client = build_client(spec.view, spec.demo)?;
    if let Some(home) = std::env::home_dir().filter(|_| !spec.demo) {
        client = client.at_home(home).map_err(Error::Ui)?.linked();
    }
    let options = WindowOptions {
        initial,
        min,
        dark: spec.theme.map(Theme::is_dark),
    };
    kestrel_macos::run(options, Box::new(client)).map_err(map_macos_error)
}

fn render_to_file(spec: RenderSpec) -> Result<(), Error> {
    let size = Size::new(f64::from(spec.width), f64::from(spec.height)).map_err(Error::Ui)?;
    let dark = spec.theme.is_dark();
    let client = build_client(spec.view, spec.demo)?;
    output::write_file(&spec.path, || render_png(&client, size, dark, spec.scale))
}

fn dump_access(spec: AccessSpec) -> Result<(), Error> {
    let measure = CoreMeasure::new().map_err(map_macos_error)?;
    let mut shell = Shell::new(true).map_err(Error::Ui)?;
    shell.present(spec.view, &measure).map_err(Error::Ui)?;
    let size = Size::new(f64::from(spec.width), f64::from(spec.height)).map_err(Error::Ui)?;
    let tree = shell.access(size, &measure).map_err(Error::Ui)?;
    if let Some(focused) = tree.focused() {
        let _ = shell
            .act(focused.key, kestrel_ui::ax::Action::Show, &measure)
            .map_err(Error::Ui)?;
    }
    write!(std::io::stdout(), "{}", tree.snapshot()).map_err(|_| Error::Output("stdout"))
}

fn execute(options: Options) -> Result<ExitCode, Error> {
    match options {
        Options::Help => {
            writeln!(std::io::stdout(), "{USAGE}").map_err(|_| Error::Output("stdout"))?;
        }
        Options::Version => writeln!(std::io::stdout(), "kestrel {}", env!("CARGO_PKG_VERSION"))
            .map_err(|_| Error::Output("stdout"))?,
        Options::Command(command) => {
            let home = std::env::home_dir().filter(|home| home.is_absolute());
            return cli::run(command, &home.ok_or(Error::Daemon("no home folder"))?);
        }
        Options::Window(spec) => run_window(spec)?,
        Options::Render(spec) => render_to_file(spec)?,
        Options::Access(spec) => dump_access(spec)?,
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match args::parse(&args).and_then(execute) {
        Ok(code) => code,
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "{err}");
            ExitCode::from(err.exit_code())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_and_images_draw_the_same_frame() {
        let size = Size::new(960.0, 600.0).unwrap();
        let client = build_client(View::Shell, true).unwrap();
        let measure = CoreMeasure::new().unwrap();
        let window_list = client.frame(size, false, &measure).unwrap();
        let png = render_png(&client, size, false, 1).unwrap();
        assert_eq!(png.get(..8), Some(b"\x89PNG\r\n\x1a\n".as_slice()));
        let mut renderer = Renderer::new().unwrap();
        assert_eq!(renderer.png(&window_list, 1).unwrap(), png);
    }

    #[test]
    fn errors_name_their_stage_on_one_line() {
        let cases = [
            (Error::Usage("unknown option"), 2u8, "usage: "),
            (Error::Ui(kestrel_ui::Error::Limit("commands")), 1u8, "ui: "),
            (
                Error::Backend(kestrel_macos::Error::Invalid("scale")),
                1u8,
                "backend: ",
            ),
            (Error::Output("open parent"), 1u8, "output: "),
        ];
        for (err, code, prefix) in cases {
            assert_eq!(err.exit_code(), code);
            let line = err.to_string();
            assert!(line.starts_with(prefix), "{line}");
            assert!(!line.contains('\n'), "{line}");
        }
    }
}
