use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

type TestResult = Result<(), Box<dyn Error>>;

const USAGE_LINE: &str = "\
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
\x20      kestrel [--version | --help] [--render <file.png> [--size WxH] [--scale 1|2]] [--demo] [--view shell|palette|note|edit|search|tasks|organized|agent] [--theme light|dark]\n";
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Result<Self, Box<dyn Error>> {
        let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
        fs::create_dir_all(base)?;
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!("kestrel-cli-{label}-{}-{id}", std::process::id()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

fn entry_names(dir: &Path) -> Result<Vec<OsString>, Box<dyn Error>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        names.push(entry?.file_name());
    }
    names.sort();
    Ok(names)
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn png_dimensions(bytes: &[u8]) -> Result<(u32, u32), &'static str> {
    if bytes.len() < 33 {
        return Err("short png");
    }
    if bytes.get(..8) != Some(b"\x89PNG\r\n\x1a\n".as_slice()) {
        return Err("signature");
    }
    if bytes.get(8..12) != Some(&13u32.to_be_bytes()[..]) {
        return Err("ihdr length");
    }
    if bytes.get(12..16) != Some(b"IHDR".as_slice()) {
        return Err("ihdr type");
    }
    let crc_bytes: [u8; 4] = bytes
        .get(29..33)
        .and_then(|s| s.try_into().ok())
        .ok_or("ihdr crc")?;
    let body = bytes.get(12..29).ok_or("ihdr body")?;
    if kestrel_base::hash::crc32(body) != u32::from_be_bytes(crc_bytes) {
        return Err("ihdr crc mismatch");
    }
    let width: [u8; 4] = bytes
        .get(16..20)
        .and_then(|s| s.try_into().ok())
        .ok_or("width")?;
    let height: [u8; 4] = bytes
        .get(20..24)
        .and_then(|s| s.try_into().ok())
        .ok_or("height")?;
    Ok((u32::from_be_bytes(width), u32::from_be_bytes(height)))
}

fn assert_single_error_line(stderr: &[u8], prefix: &str) -> Result<String, Box<dyn Error>> {
    let text = String::from_utf8(stderr.to_vec())?;
    assert!(text.starts_with(prefix), "stderr was {text:?}");
    assert!(text.ends_with('\n'), "stderr missing newline: {text:?}");
    assert_eq!(
        text.lines().count(),
        1,
        "stderr had multiple lines: {text:?}"
    );
    Ok(text)
}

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
fn help_prints_usage() -> TestResult {
    let out = Command::new(env!("CARGO_BIN_EXE_kestrel"))
        .arg("--help")
        .output()?;
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8(out.stdout)?, USAGE_LINE);
    assert!(out.stderr.is_empty());
    Ok(())
}

#[test]
fn unknown_and_rejected_arguments_exit_2_without_echoing_values() -> TestResult {
    let non_utf8 = OsString::from_vec(vec![0xff, b'x', 0xfe]);
    let cases: Vec<(Vec<OsString>, &[&str])> = vec![
        (vec![OsString::from("--bogus")], &["--bogus"]),
        (
            vec![
                OsString::from("-NSApplicationCrashOnExceptions"),
                OsString::from("NO"),
            ],
            &["NSApplicationCrashOnExceptions", "NO"],
        ),
        (vec![OsString::from("-psn_0_1")], &["-psn_0_1", "psn"]),
        (vec![OsString::from("")], &[]),
        (vec![non_utf8.clone()], &[]),
        (vec![OsString::from("--theme"), non_utf8], &[]),
        (
            vec![
                OsString::from("--render"),
                OsString::from("secret-name.PNG"),
            ],
            &["secret-name"],
        ),
        (
            vec![OsString::from("--render"), OsString::from(".png")],
            &[".png"],
        ),
        (
            vec![
                OsString::from("--render"),
                OsString::from("too-big.png"),
                OsString::from("--size"),
                OsString::from("4000x2501"),
                OsString::from("--scale"),
                OsString::from("2"),
            ],
            &["too-big", "4000x2501"],
        ),
        (
            vec![OsString::from("--scale"), OsString::from("2")],
            &["--scale"],
        ),
        (
            vec![OsString::from("--view"), OsString::from("probe")],
            &["probe"],
        ),
        (
            vec![OsString::from("--help"), OsString::from("--demo")],
            &["--help", "--demo"],
        ),
    ];

    let tmp = TempDir::new("usage")?;
    for (args, forbidden) in cases {
        let out = Command::new(env!("CARGO_BIN_EXE_kestrel"))
            .current_dir(&tmp.0)
            .args(&args)
            .output()?;
        assert!(entry_names(&tmp.0)?.is_empty());
        assert_eq!(out.status.code(), Some(2), "args={args:?}");
        assert!(out.stdout.is_empty(), "args={args:?}");
        let line = assert_single_error_line(&out.stderr, "usage: ")?;
        for needle in forbidden {
            assert!(
                !line.contains(needle),
                "stderr leaked {needle:?} in {line:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn closed_stderr_keeps_the_exit_code() -> TestResult {
    let (reader, writer) = std::io::pipe()?;
    drop(reader);
    let status = Command::new(env!("CARGO_BIN_EXE_kestrel"))
        .arg("--bogus")
        .stderr(writer)
        .status()?;
    assert_eq!(status.code(), Some(2));
    Ok(())
}

#[test]
fn render_output_atomically_replaces_and_rejects_unsafe_targets() -> TestResult {
    let tmp = TempDir::new("output")?;
    let deep = tmp.0.join("deep");
    let sub = deep.join("sub");
    fs::create_dir_all(&sub)?;
    symlink(&sub, tmp.0.join("link"))?;

    let out = Command::new(env!("CARGO_BIN_EXE_kestrel"))
        .current_dir(&tmp.0)
        .args([
            "--render",
            "link/../shot.png",
            "--size",
            "200x200",
            "--scale",
            "1",
            "--view",
            "shell",
        ])
        .output()?;
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());

    let real_file = deep.join("shot.png");
    let first_bytes = fs::read(&real_file)?;
    assert_eq!(png_dimensions(&first_bytes)?, (200, 200));
    assert_eq!(
        fs::metadata(&real_file)?.permissions().mode() & 0o7777,
        0o600
    );
    assert_eq!(
        entry_names(&deep)?,
        vec![OsString::from("shot.png"), OsString::from("sub")]
    );

    fs::write(&real_file, b"sentinel-old-content")?;
    fs::set_permissions(&real_file, fs::Permissions::from_mode(0o644))?;
    let mut old_handle = File::open(&real_file)?;

    let out = Command::new(env!("CARGO_BIN_EXE_kestrel"))
        .current_dir(&tmp.0)
        .args([
            "--theme",
            "dark",
            "--render",
            "link/../shot.png",
            "--size",
            "240x200",
            "--scale",
            "2",
        ])
        .output()?;
    assert_eq!(out.status.code(), Some(0));
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());

    let replaced_bytes = fs::read(&real_file)?;
    assert_eq!(png_dimensions(&replaced_bytes)?, (480, 400));
    assert_eq!(
        fs::metadata(&real_file)?.permissions().mode() & 0o7777,
        0o600
    );
    let mut old_bytes = Vec::new();
    old_handle.read_to_end(&mut old_bytes)?;
    assert_eq!(old_bytes, b"sentinel-old-content");
    assert_eq!(
        entry_names(&deep)?,
        vec![OsString::from("shot.png"), OsString::from("sub")]
    );

    let keep_target = tmp.0.join("real-target.png");
    fs::write(&keep_target, b"must-not-change")?;
    let live_link = tmp.0.join("live-link.png");
    symlink(&keep_target, &live_link)?;
    let broken_link = tmp.0.join("broken-link.png");
    symlink(tmp.0.join("never-created.png"), &broken_link)?;
    let dir_target = tmp.0.join("dir-target.png");
    fs::create_dir(&dir_target)?;
    let fifo_target = tmp.0.join("fifo-target.png");
    let mkfifo = Command::new("/usr/bin/mkfifo").arg(&fifo_target).status()?;
    assert!(mkfifo.success());
    let missing_parent = tmp.0.join("missing-parent-dir/out.png");

    for (target, leak_token) in [
        (&live_link, "live-link"),
        (&broken_link, "broken-link"),
        (&dir_target, "dir-target"),
        (&fifo_target, "fifo-target"),
        (&missing_parent, "missing-parent-dir"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_kestrel"))
            .args([
                OsStr::new("--render"),
                target.as_os_str(),
                OsStr::new("--size"),
                OsStr::new("200x200"),
            ])
            .output()?;
        assert_eq!(out.status.code(), Some(1), "target={target:?}");
        assert!(out.stdout.is_empty(), "target={target:?}");
        let line = assert_single_error_line(&out.stderr, "output: ")?;
        assert!(!line.contains(leak_token), "stderr leaked path: {line:?}");
    }

    assert_eq!(fs::read(&keep_target)?, b"must-not-change");
    assert!(fs::symlink_metadata(&live_link)?.file_type().is_symlink());
    assert!(fs::symlink_metadata(&broken_link)?.file_type().is_symlink());
    assert!(!tmp.0.join("never-created.png").exists());
    assert!(dir_target.is_dir());
    assert!(fs::symlink_metadata(&fifo_target)?.file_type().is_fifo());
    assert!(!tmp.0.join("missing-parent-dir").exists());
    assert_eq!(
        entry_names(&tmp.0)?,
        vec![
            OsString::from("broken-link.png"),
            OsString::from("deep"),
            OsString::from("dir-target.png"),
            OsString::from("fifo-target.png"),
            OsString::from("link"),
            OsString::from("live-link.png"),
            OsString::from("real-target.png"),
        ]
    );
    Ok(())
}

#[test]
fn render_shell_six_size_scale_combinations_write_expected_ihdr_dimensions() -> TestResult {
    let tmp = TempDir::new("matrix")?;
    let cases = [
        (960u32, 600u32, 1u8, "light", false),
        (960, 600, 2, "dark", true),
        (1440, 900, 1, "light", true),
        (1440, 900, 2, "dark", false),
        (2560, 1440, 1, "light", false),
        (2560, 1440, 2, "dark", true),
    ];

    for (w, h, scale, theme, demo) in cases {
        let file = tmp.0.join(format!("shell-{w}x{h}-{scale}x.png"));
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kestrel"));
        cmd.args([
            OsStr::new("--render"),
            file.as_os_str(),
            OsStr::new("--view"),
            OsStr::new("shell"),
            OsStr::new("--size"),
            OsStr::new(&format!("{w}x{h}")),
            OsStr::new("--scale"),
            OsStr::new(&scale.to_string()),
            OsStr::new("--theme"),
            OsStr::new(theme),
        ]);
        if demo {
            cmd.arg("--demo");
        }
        let out = cmd.output()?;
        assert_eq!(out.status.code(), Some(0), "{w}x{h}@{scale}x");
        assert!(out.stdout.is_empty(), "{w}x{h}@{scale}x");
        assert!(out.stderr.is_empty(), "{w}x{h}@{scale}x");
        assert_eq!(fs::metadata(&file)?.permissions().mode() & 0o7777, 0o600);
        let bytes = fs::read(&file)?;
        assert_eq!(
            png_dimensions(&bytes)?,
            (w * u32::from(scale), h * u32::from(scale)),
            "{w}x{h}@{scale}x"
        );
    }
    Ok(())
}

#[test]
fn mcp_without_a_daemon_stays_on_stdio() -> TestResult {
    use std::io::Write;
    use std::process::Stdio;
    let home = TempDir::new("mcp")?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_kestrel"))
        .arg("mcp")
        .env("HOME", &home.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let requests = r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_notes"}}
{"jsonrpc":"2.0","id":4,"method":"ping"}
"#;
    child
        .stdin
        .take()
        .ok_or("stdin")?
        .write_all(requests.as_bytes())?;
    let output = child.wait_with_output()?;
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stderr)?.lines().count(), 1);
    let out = String::from_utf8(output.stdout)?;
    assert_eq!(out.lines().count(), 4);
    assert!(
        out.contains("\"tools\":[]")
            && out.contains("\"isError\":true")
            && out.contains("\"id\":4"),
        "{out}"
    );
    assert!(entry_names(&home.0)?.is_empty());
    Ok(())
}
