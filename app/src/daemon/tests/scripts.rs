use super::agents::{LONGEST, refused};
use super::terminals::{anyone, ghostty};
use super::*;
use crate::daemon::ghostty::Job;
use crate::terminal::work;
use kestrel_proto::{Part, Scripts, Service, Source, Stage, Terminal};
use std::sync::mpsc::Receiver;

const SERVER: &str = "#!/bin/sh\necho \"$PORT\" >> starts\n[ -f well ] || exit 7\nwhile [ ! -f enough ]; do /usr/bin/nc -l 127.0.0.1 \"$PORT\" < answer; done\n";

struct Yard {
    place: Place,
    folder: String,
    space: Id,
    wire: Wire,
    asked: Receiver<Job>,
    daemon: Option<Running>,
}

fn program(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

impl Yard {
    fn new(config: &str) -> Self {
        let place = Place::new();
        let folder = place.folder("작업");
        let write = |name: &str| Path::new(&folder).join(name);
        fs::write(write("kestrel.json"), config).unwrap();
        fs::write(write("answer"), "HTTP/1.1 200 OK\r\n\r\n").unwrap();
        program(&write("serve.sh"), SERVER);
        program(
            &write("setup.sh"),
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > made\n",
        );
        program(&write("shell"), "#!/bin/sh\nshift 5\nexec \"$@\"\n");
        let (hand, asked) = ghostty();
        let daemon = Some(place.start_by(anyone, hand));
        let mut wire = place.join(Mode::Window);
        add(&mut wire, &folder).unwrap();
        let space = list(&mut wire)[0].spaces[0].id;
        Self {
            place,
            folder,
            space,
            wire,
            asked,
            daemon,
        }
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(Path::new(&self.folder).join(name)).unwrap_or_default()
    }

    fn scripts(&mut self) -> Scripts {
        match self.wire.ask(Call::Scripts { space: self.space }) {
            Ok(Reply::Scripts(Some(scripts))) => scripts,
            other => panic!("{other:?}"),
        }
    }

    fn launch(&mut self, name: &str, digest: &str) -> Result<Reply, Trouble> {
        self.wire.ask(Call::Launch {
            space: self.space,
            name: name.to_owned(),
            digest: digest.to_owned(),
        })
    }

    fn trust(&mut self) -> String {
        let Scripts { space, digest, .. } = self.scripts();
        let trust = Call::Trust {
            space,
            digest: digest.clone(),
        };
        assert_eq!(self.wire.ask(trust), Ok(Reply::Done));
        digest
    }

    fn run(&mut self, name: &str, digest: &str) -> (Id, thread::JoinHandle<Option<PathBuf>>) {
        let Ok(Reply::Added(id)) = self.launch(name, digest) else {
            panic!()
        };
        assert!(matches!(
            self.asked.recv_timeout(LONGEST),
            Ok(Job::Open { .. })
        ));
        let (home, shell) = (self.place.0.clone(), Path::new(&self.folder).join("shell"));
        (id, thread::spawn(move || work(&home, id, &shell)))
    }

    fn until(&mut self, id: Id, done: impl Fn(&Terminal) -> bool) -> Terminal {
        let start = Instant::now();
        loop {
            let Ok(Reply::Overview(seen)) = self.wire.ask(Call::Watch) else {
                panic!()
            };
            let one = seen.terminals.into_iter().find(|one| one.id == id);
            if let Some(one) = one.clone().filter(&done) {
                return one;
            }
            assert!(start.elapsed() < LONGEST, "{one:?}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn close(mut self) {
        drop(self.wire);
        self.daemon.take().unwrap().stop();
    }
}

#[test]
fn nothing_runs_before_it_is_trusted_and_a_change_asks_again() {
    let config = r#"{"setup":["./setup.sh","a b","answer"],"servers":[{"name":"웹","command":["./serve.sh"],"port":"PORT"}]}"#;
    let mut yard = Yard::new(config);
    let seen = yard.scripts();
    let names: Vec<_> = seen.all.iter().map(|one| (one.part, &*one.name)).collect();
    assert_eq!(names, [(Part::Setup, "준비"), (Part::Server, "웹")]);
    assert!(!seen.trusted && seen.all[0].program.ends_with("/작업/setup.sh"));
    for name in ["준비", "웹"] {
        let refusal = refused(yard.launch(name, &seen.digest));
        assert_eq!(refusal, Refusal::Untrusted);
    }
    let wrong = Call::Trust {
        space: yard.space,
        digest: "0".repeat(64),
    };
    assert_eq!(refused(yard.wire.ask(wrong)), Refusal::Untrusted);
    let digest = yard.trust();
    assert!(yard.scripts().trusted);
    let (id, helper) = yard.run("준비", &digest);
    helper.join().unwrap().unwrap();
    assert_eq!(yard.read("made"), "a b\nanswer\n");
    let ended = yard.until(id, |one| one.ended.is_some());
    assert_eq!(ended.ended.unwrap().code, Some(0));
    let folder = PathBuf::from(&yard.folder);
    let setup = fs::read_to_string(folder.join("setup.sh")).unwrap();
    let config = |text: &str| fs::write(folder.join("kestrel.json"), text).unwrap();
    let whole = yard.read("kestrel.json");
    for (name, text) in [
        ("setup.sh", setup.clone() + "\n"),
        ("answer", "다른 글".to_owned()),
        ("kestrel.json", whole.clone() + " "),
    ] {
        let old = yard.read(name);
        fs::write(folder.join(name), text).unwrap();
        assert!(!yard.scripts().trusted, "{name}");
        assert_eq!(refused(yard.launch("준비", &digest)), Refusal::Untrusted);
        fs::write(folder.join(name), old).unwrap();
        assert!(yard.scripts().trusted, "{name}");
    }
    for (text, refusal) in [
        ("{", Refusal::Invalid),
        (r#"{"setup":["../밖.sh"]}"#, Refusal::Uninstalled),
        (r#"{"setup":["./없음.sh"]}"#, Refusal::Uninstalled),
        (r#"{"setup":["./answer"]}"#, Refusal::Uninstalled),
    ] {
        config(text);
        let space = yard.space;
        assert_eq!(refused(yard.wire.ask(Call::Scripts { space })), refusal);
    }
    fs::remove_file(folder.join("kestrel.json")).unwrap();
    let space = yard.space;
    let none = yard.wire.ask(Call::Scripts { space });
    assert_eq!(none, Ok(Reply::Scripts(None)));
    let audit = yard.place.0.join(".kestrel/audit/decisions.jsonl");
    let audit = fs::read_to_string(audit).unwrap();
    assert!(audit.contains("\"act\":\"trusted\"") && audit.contains(&digest));
    yard.close();
}

#[test]
fn a_dead_server_comes_back_as_its_rule_says() {
    let config = r#"{"servers":[{"name":"웹","command":["./serve.sh"],"port":"PORT","health":"/","restart":"on_failure"}]}"#;
    let mut yard = Yard::new(config);
    let digest = yard.trust();
    let (id, helper) = yard.run("웹", &digest);
    helper.join().unwrap().unwrap();
    let gave_up = yard.until(id, |one| one.ended.is_some());
    assert_eq!(gave_up.ended.unwrap().code, Some(7));
    assert_eq!(gave_up.service.unwrap().restarts, 5);
    let starts = yard.read("starts");
    assert_eq!(starts.lines().count(), 6);
    fs::write(Path::new(&yard.folder).join("well"), "").unwrap();
    let (id, helper) = yard.run("웹", &digest);
    let well = |one: &Terminal| {
        one.service
            .as_ref()
            .is_some_and(|one| one.healthy == Some(true))
    };
    let Service { port, .. } = yard.until(id, well).service.unwrap();
    assert!(port.is_some_and(|port| port >= 1_024));
    assert_eq!(refused(yard.launch("웹", &digest)), Refusal::Taken(id));
    fs::write(Path::new(&yard.folder).join("enough"), "").unwrap();
    helper.join().unwrap().unwrap();
    let ended = yard.until(id, |one| one.stage() == Stage::Open);
    assert!(ended.ended.is_some());
    yard.close();
}

#[test]
fn a_server_left_out_of_the_trusted_file_does_not_come_back() {
    let config = r#"{"servers":[{"name":"웹","command":["./serve.sh"],"port":"PORT","health":"/","restart":"always"}]}"#;
    let mut yard = Yard::new(config);
    let folder = PathBuf::from(&yard.folder);
    fs::write(folder.join("well"), "").unwrap();
    let digest = yard.trust();
    let (id, helper) = yard.run("웹", &digest);
    yard.until(id, |one| {
        let service = one.service.as_ref();
        service.is_some_and(|one| one.healthy == Some(true))
    });
    let other = r#"{"servers":[{"name":"딴것","command":["./setup.sh"]}]}"#;
    fs::write(folder.join("kestrel.json"), other).unwrap();
    yard.trust();
    fs::write(folder.join("enough"), "").unwrap();
    helper.join().unwrap().unwrap();
    let ended = yard.until(id, |one| one.ended.is_some());
    assert_eq!(ended.service.unwrap().restarts, 0);
    assert_eq!(yard.read("starts").lines().count(), 1);
    yard.close();
}

#[test]
fn a_workspace_is_put_away_only_after_it_is_cleaned() {
    let config = r#"{"archive":["./clean.sh"]}"#;
    let mut yard = Yard::new("{}");
    let folder = PathBuf::from(&yard.folder);
    yard.close_git(&folder);
    let project = list(&mut yard.wire)[0].id;
    let made = yard.wire.ask(Call::Make {
        project,
        source: Source::New("둘째".into()),
    });
    let Ok(Reply::Added(space)) = made else {
        panic!("{made:?}")
    };
    let spaces = list(&mut yard.wire)[0].spaces.clone();
    let path = spaces
        .iter()
        .find(|one| one.id == space)
        .unwrap()
        .path
        .clone();
    fs::write(Path::new(&path).join("kestrel.json"), config).unwrap();
    fs::copy(folder.join("shell"), Path::new(&path).join("shell")).unwrap();
    (yard.space, yard.folder) = (space, path.clone());
    for code in [1, 0] {
        let text = format!("#!/bin/sh\nexit {code}\n");
        program(&Path::new(&path).join("clean.sh"), &text);
        let digest = yard.trust();
        let (id, helper) = yard.run("정리", &digest);
        helper.join().unwrap().unwrap();
        yard.until(id, |one| one.ended.is_some());
        let spaces = list(&mut yard.wire)[0].spaces.clone();
        let one = spaces.iter().find(|one| one.id == space).unwrap();
        assert_eq!(one.archived, code == 0);
    }
    yard.close();
}

impl Yard {
    fn close_git(&self, folder: &Path) {
        for arguments in [
            &["init", "-q", "-b", "main"][..],
            &["add", "-A"],
            &[
                "-c",
                "user.name=a",
                "-c",
                "user.email=a@b",
                "commit",
                "-qm",
                "첫",
            ],
        ] {
            let git = Command::new("/usr/bin/git")
                .args(arguments)
                .current_dir(folder)
                .env("HOME", &self.place.0)
                .status();
            assert!(git.unwrap().success());
        }
    }
}
