use crate::daemon;
use crate::state::{ROOT, private};
use kestrel_base::id::Id;
use kestrel_sys::process::{ExitStatus, Spawn};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const LAUNCHCTL: &str = "/bin/launchctl";
const PASSED: [&str; 9] = [
    "PATH",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "SSH_AUTH_SOCK",
];

fn string(text: &str) -> Option<String> {
    let text = Some(text).filter(|text| !text.contains(char::is_control))?;
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    Some(format!("<string>{}</string>", text.replace('>', "&gt;")))
}

fn job(label: &str, program: &str, log: &str, variables: &[(&str, String)]) -> Option<String> {
    let (label, program, log) = (string(label)?, string(program)?, string(log)?);
    let variables = variables.iter().filter_map(|(name, value)| {
        let value = string(value)?;
        Some(format!("<key>{name}</key>{value}"))
    });
    let variables: String = variables.collect();
    Some(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
         <key>Label</key>{label}\
         <key>ProgramArguments</key><array>{program}<string>daemon</string></array>\
         <key>EnvironmentVariables</key><dict>{variables}</dict>\
         <key>StandardErrorPath</key>{log}\
         <key>ProcessType</key><string>Interactive</string>\
         <key>RunAtLoad</key><true/><key>LaunchOnlyOnce</key><true/></dict></plist>\n"
    ))
}

pub(crate) fn launch(home: &Path) -> Option<()> {
    let program = std::env::current_exe().ok()?;
    let uid = daemon::log_file(home)?.metadata().ok()?.uid();
    let passed = PASSED.into_iter();
    let passed = passed.filter_map(|name| Some((name, std::env::var(name).ok()?)));
    let own = [("HOME", home.to_str()?.to_owned())];
    let variables: Vec<_> = own.into_iter().chain(passed).collect();
    let label = format!("dev.kestrel.daemon.{}", Id::new().ok()?);
    let log = daemon::log_path(home);
    let job = job(&label, program.to_str()?, log.to_str()?, &variables)?;
    let run = private(home, "run").ok()?;
    let name = format!("{label}.plist");
    let written = run.create_file(Path::new(&name));
    let written = written.is_ok_and(|mut file| file.write_all(job.as_bytes()).is_ok());
    let path = home.join(ROOT).join("run").join(&name);
    let started = written.then(|| {
        let mut spawn = Spawn::new(Path::new(LAUNCHCTL)).ok()?;
        spawn.args(["bootstrap", &format!("gui/{uid}")]).ok()?;
        spawn.arg(path.as_os_str()).ok()?;
        let ended = spawn.spawn().ok()?.wait().ok()?;
        (ended == ExitStatus::Exited(0)).then_some(())
    });
    let _ = run.remove_file(Path::new(&name));
    started?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn values_reach_launchd_as_they_are() {
        let odd = "/tmp/가 나/<b>&amp;\"'$(id)".to_owned();
        let variables = [("PATH", odd.clone()), ("LANG", "a\nb".to_owned())];
        let written = job("dev.label", &odd, "/log", &variables).unwrap();
        let name = format!("kestrel-job-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, written).unwrap();
        let read = |key: &str| {
            let mut read = Command::new("/usr/bin/plutil");
            read.args(["-extract", key, "raw", "-n", "-o", "-"]);
            String::from_utf8(read.arg(&path).output().unwrap().stdout).unwrap()
        };
        assert_eq!(read("Label"), "dev.label");
        assert_eq!(read("ProgramArguments.0"), odd);
        assert_eq!(read("ProgramArguments.1"), "daemon");
        assert_eq!(read("ProgramArguments"), "2");
        assert_eq!(read("EnvironmentVariables.PATH"), odd);
        assert_eq!(read("EnvironmentVariables"), "PATH");
        assert_eq!(read("LaunchOnlyOnce"), "true");
        std::fs::remove_file(path).unwrap();
        assert_eq!(job("a", "/tmp/\u{1}", "/log", &[]), None);
    }
}
