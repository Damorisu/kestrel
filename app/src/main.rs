mod args;
mod output;
mod probe;

use args::{Options, RenderSpec, Theme, View, WindowSpec};
use kestrel_macos::{Client, CoreMeasure, Renderer, WindowOptions};
use kestrel_ui::Size;
use probe::Probe;
use std::ffi::OsString;
use std::fmt;
use std::io::Write;
use std::process::ExitCode;

const USAGE: &str = "usage: kestrel [--version | --help] [--render <file.png> [--size WxH] [--scale 1|2]] [--demo] [--view probe] [--theme light|dark]";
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
}

impl Error {
    const fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Ui(_) | Self::Backend(_) | Self::Output(_) => 1,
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
        }
    }
}

fn map_macos_error(err: kestrel_macos::Error) -> Error {
    match err {
        kestrel_macos::Error::Ui(ui) => Error::Ui(ui),
        other => Error::Backend(other),
    }
}

fn build_client(view: View, demo: bool) -> Box<dyn Client> {
    match (view, demo) {
        (View::Probe, _) => Box::new(Probe::new()),
    }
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
    let client = build_client(spec.view, spec.demo);
    let options = WindowOptions {
        initial,
        min,
        dark: spec.theme.map(Theme::is_dark),
    };
    kestrel_macos::run(options, client).map_err(map_macos_error)
}

fn render_to_file(spec: RenderSpec) -> Result<(), Error> {
    let size = Size::new(f64::from(spec.width), f64::from(spec.height)).map_err(Error::Ui)?;
    let dark = spec.theme.is_dark();
    let client = build_client(spec.view, spec.demo);
    output::write_png(&spec.path, || {
        render_png(client.as_ref(), size, dark, spec.scale)
    })
}

fn execute(options: Options) -> Result<(), Error> {
    match options {
        Options::Help => {
            writeln!(std::io::stdout(), "{USAGE}").map_err(|_| Error::Output("stdout"))
        }
        Options::Version => writeln!(std::io::stdout(), "kestrel {}", env!("CARGO_PKG_VERSION"))
            .map_err(|_| Error::Output("stdout")),
        Options::Window(spec) => run_window(spec),
        Options::Render(spec) => render_to_file(spec),
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Err(err) = args::parse(&args).and_then(execute) else {
        return ExitCode::SUCCESS;
    };
    let _ = writeln!(std::io::stderr(), "{err}");
    ExitCode::from(err.exit_code())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_ui::Fixed;

    #[test]
    fn window_and_png_paths_share_same_probe_client_frame() {
        let size = Size::new(960.0, 600.0).unwrap();
        let plain = build_client(View::Probe, false);
        let demo = build_client(View::Probe, true);

        for dark in [false, true] {
            let from_plain = plain.frame(size, dark, &Fixed).unwrap();
            let from_demo = demo.frame(size, dark, &Fixed).unwrap();
            assert_eq!(from_plain, from_demo);
        }

        let measure = CoreMeasure::new().unwrap();
        let window_list = plain.frame(size, false, &measure).unwrap();
        let png = render_png(plain.as_ref(), size, false, 1).unwrap();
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
