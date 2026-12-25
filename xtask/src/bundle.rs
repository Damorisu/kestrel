use crate::{ci, out};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const NAME: &str = "Kestrel.app";
const CODESIGN: &str = "/usr/bin/codesign";
const AUTOMATION: &str = "com.apple.security.automation.apple-events";
const PARTS: [&str; 7] = [
    "Contents",
    "Contents/Info.plist",
    "Contents/MacOS",
    "Contents/MacOS/kestrel",
    "Contents/Resources",
    "Contents/_CodeSignature",
    "Contents/_CodeSignature/CodeResources",
];

type Result<T> = std::result::Result<T, String>;

struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run(root: &Path) -> bool {
    if !ci::cargo(
        root,
        &["build", "--release", "--locked", "--package", "kestrel"],
    ) {
        return false;
    }
    let release = root.join("target/release");
    match publish(&release, &release.join("kestrel"), sign) {
        Ok(app) => {
            let app = app.strip_prefix(root).unwrap_or(&app);
            out::line(format_args!("bundle: {}", app.display()));
            true
        }
        Err(error) => {
            out::error(format_args!("bundle: {error}"));
            false
        }
    }
}

fn plist() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let texts = [
        ("CFBundleExecutable", "kestrel"),
        ("CFBundleIdentifier", "dev.kestrel.app"),
        ("CFBundleName", "Kestrel"),
        ("CFBundleDisplayName", "Kestrel"),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", version),
        ("CFBundleVersion", "1"),
        ("LSMinimumSystemVersion", "14.2"),
        ("NSPrincipalClass", "NSApplication"),
        (
            "NSAppleEventsUsageDescription",
            "프로젝트의 터미널을 Ghostty에서 열고 앞으로 가져옵니다.",
        ),
    ];
    let texts = texts.map(|(key, text)| format!("<key>{key}</key><string>{text}</string>\n"));
    dictionary(&format!(
        "{}<key>NSHighResolutionCapable</key><true/>\n",
        texts.concat()
    ))
}

fn dictionary(members: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n{members}</dict></plist>\n"
    )
}

fn publish(
    folder: &Path,
    program: &Path,
    sign: impl FnOnce(&Path) -> Result<()>,
) -> Result<PathBuf> {
    let failed = |step: &'static str| move |error: std::io::Error| format!("{step}: {error}");
    let app = folder.join(NAME);
    let replaced = is_ours(&app)?;
    let work = Work(folder.join(format!(".bundle-{}", std::process::id())));
    fs::create_dir(&work.0).map_err(failed("work folder"))?;
    let (fresh, old) = (work.0.join(NAME), work.0.join("old"));
    let contents = fresh.join("Contents");
    for part in ["MacOS", "Resources"] {
        fs::create_dir_all(contents.join(part)).map_err(failed("folders"))?;
    }
    fs::copy(program, contents.join("MacOS/kestrel")).map_err(failed("program"))?;
    fs::write(contents.join("Info.plist"), plist()).map_err(failed("Info.plist"))?;
    sign(&fresh)?;
    if replaced {
        fs::rename(&app, &old).map_err(failed("replace"))?;
    }
    if let Err(error) = fs::rename(&fresh, &app) {
        if replaced {
            fs::rename(&old, &app).map_err(failed("restore"))?;
        }
        return Err(failed("publish")(error));
    }
    Ok(app)
}

fn is_ours(app: &Path) -> Result<bool> {
    let mut left = vec![app.to_path_buf()];
    while let Some(path) = left.pop() {
        let kind = match fs::symlink_metadata(&path) {
            Ok(found) => found.file_type(),
            Err(error) if path == app && error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(false);
            }
            Err(error) => return Err(format!("existing bundle: {error}")),
        };
        let known = path == app
            || path
                .strip_prefix(app)
                .is_ok_and(|part| PARTS.iter().any(|known| part == Path::new(known)));
        if !known || !(kind.is_dir() || kind.is_file() && path != app) {
            return Err("existing bundle has unexpected contents".to_owned());
        }
        if kind.is_dir() {
            for entry in fs::read_dir(&path).map_err(|error| error.to_string())? {
                left.push(entry.map_err(|error| error.to_string())?.path());
            }
        }
    }
    Ok(true)
}

fn sign(app: &Path) -> Result<()> {
    let rights = app.with_extension("entitlements");
    let allowed = dictionary(&format!("<key>{AUTOMATION}</key><true/>\n"));
    fs::write(&rights, allowed).map_err(|error| format!("entitlements: {error}"))?;
    let rights = rights.to_str().ok_or("entitlements: path")?;
    let runtime = ["--force", "--sign", "-", "--options", "runtime"];
    codesign(&[&runtime[..], &["--entitlements", rights]].concat(), app)?;
    verify(app)
}

fn verify(app: &Path) -> Result<()> {
    codesign(&["--verify", "--strict"], app)?;
    if codesign(&["--display", "--verbose=2"], app)?.contains("(adhoc,runtime)") {
        Ok(())
    } else {
        Err("signature flags".to_owned())
    }
}

fn codesign(args: &[&str], app: &Path) -> Result<String> {
    let done = Command::new(CODESIGN).args(args).arg(app).output();
    let done = done.map_err(|error| format!("codesign: {error}"))?;
    let told = String::from_utf8_lossy(&done.stderr).into_owned();
    if done.status.success() {
        Ok(told)
    } else {
        Err(format!("codesign {}: {}", done.status, told.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn folder() -> Work {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "xtask-bundle-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let folder = Work(std::env::temp_dir().join(name));
        fs::create_dir(&folder.0).unwrap();
        folder
    }

    fn program() -> PathBuf {
        std::env::current_exe().unwrap()
    }

    fn mark(text: &'static str) -> impl FnOnce(&Path) -> Result<()> {
        move |app| fs::write(app.join("Contents/Info.plist"), text).map_err(|e| e.to_string())
    }

    fn marked(app: &Path) -> String {
        fs::read_to_string(app.join("Contents/Info.plist")).unwrap()
    }

    #[test]
    fn a_signed_bundle_can_be_made_twice() {
        let folder = folder();
        for _ in 0..2 {
            let app = publish(&folder.0, &program(), sign).unwrap();
            assert!(is_ours(&app).unwrap());
            let made = fs::metadata(app.join("Contents/MacOS/kestrel")).unwrap();
            assert_eq!(made.permissions().mode() & 0o111, 0o111);
            let lint = Command::new("/usr/bin/plutil")
                .args(["-lint", "-s"])
                .arg(app.join("Contents/Info.plist"))
                .status();
            assert!(lint.unwrap().success());
            let rights = Command::new(CODESIGN)
                .args(["--display", "--entitlements", "-", "--xml"])
                .arg(&app)
                .output();
            let rights = String::from_utf8(rights.unwrap().stdout).unwrap();
            assert!(rights.contains(&format!("<key>{AUTOMATION}</key><true/>")));
            assert_eq!(rights.matches("<key>").count(), 1);
            assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
        }
    }

    #[test]
    fn a_failed_signature_keeps_the_previous_bundle() {
        let folder = folder();
        let app = publish(&folder.0, &program(), mark("first")).unwrap();
        let refused = publish(&folder.0, &program(), |_| Err("refused".to_owned()));
        assert_eq!(refused, Err("refused".to_owned()));
        assert_eq!(marked(&app), "first");
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
        publish(&folder.0, &program(), mark("second")).unwrap();
        assert_eq!(marked(&app), "second");
    }

    #[test]
    fn links_and_unknown_contents_are_left_alone() {
        let changes: [fn(&Path); 4] = [
            |app| fs::write(app.join("Contents/notes.txt"), "mine").unwrap(),
            |app| symlink("/usr/bin/true", app.join("Contents/Resources/link")).unwrap(),
            |app| {
                fs::remove_dir_all(app).unwrap();
                fs::write(app, "a file").unwrap();
            },
            |app| {
                let moved = app.with_extension("moved");
                fs::rename(app, &moved).unwrap();
                symlink(moved, app).unwrap();
            },
        ];
        for change in changes {
            let folder = folder();
            let app = publish(&folder.0, &program(), mark("first")).unwrap();
            change(&app);
            let before = fs::symlink_metadata(&app).unwrap().modified().unwrap();
            assert!(publish(&folder.0, &program(), mark("second")).is_err());
            let after = fs::symlink_metadata(&app).unwrap().modified().unwrap();
            assert_eq!(before, after);
        }
    }

    #[test]
    fn a_loose_signature_is_refused() {
        let folder = folder();
        let loose = |app: &Path| codesign(&["--force", "--sign", "-"], app).map(drop);
        let app = publish(&folder.0, &program(), loose).unwrap();
        assert_eq!(verify(&app), Err("signature flags".to_owned()));
    }
}
