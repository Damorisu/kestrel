use super::QUIET;
use super::find::{Answer, Request, answer};
use kestrel_search::Index;
use kestrel_vault::{Meta, Moved, Result, Watch, split, stem};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

const PAUSE: Duration = Duration::from_secs(5);
const REST_SHARE: u32 = 50;
const SOON: Duration = Duration::from_millis(100);
const ANSWER: Duration = Duration::from_millis(4);

pub(super) enum Ask {
    Round,
    One(String),
    Move(String, String, Sender<Result<Moved>>),
    Find(Request),
}

pub(super) enum Found {
    Note(String, Option<Meta>),
    Answer(Answer),
    One,
    Round {
        listed: Option<bool>,
        took: Duration,
        quiet: bool,
    },
}

pub(super) struct Lookout {
    ask: Sender<Ask>,
    found: Receiver<Found>,
    waiting: usize,
    rest: Duration,
    next: Instant,
}

impl Lookout {
    pub(super) fn start(watch: Watch) -> std::io::Result<Self> {
        let (ask, asked) = channel();
        let (tell, found) = channel();
        let builder = thread::Builder::new().name("vault".to_owned());
        builder.spawn(move || run(watch, &asked, &tell))?;
        let mut lookout = Self {
            ask,
            found,
            waiting: 0,
            rest: PAUSE,
            next: Instant::now(),
        };
        lookout.ask(Ask::Round);
        Ok(lookout)
    }

    pub(super) fn ask(&mut self, ask: Ask) -> bool {
        let sent = self.ask.send(ask).is_ok();
        self.waiting += usize::from(sent);
        sent
    }

    pub(super) fn hurry(&mut self) {
        self.next = Instant::now();
    }

    pub(super) fn patrol(&mut self, now: Instant) {
        if self.waiting == 0 && now >= self.next {
            self.ask(Ask::Round);
        }
    }

    pub(super) fn collect(&mut self, now: Instant) -> Vec<Found> {
        let found: Vec<_> = self.found.try_iter().collect();
        for one in &found {
            if let Found::Round { took, quiet, .. } = one {
                if *quiet {
                    self.rest = PAUSE.max(*took * REST_SHARE);
                }
                self.next = now + self.rest;
            }
            self.waiting -= usize::from(!matches!(one, Found::Note(..)));
        }
        found
    }

    pub(super) const fn pace(&self, finding: bool) -> Duration {
        match self.waiting {
            _ if finding => ANSWER,
            0 => QUIET,
            _ => SOON,
        }
    }
}

fn run(mut watch: Watch, asked: &Receiver<Ask>, tell: &Sender<Found>) {
    let Ok(vault) = watch.vault().try_clone() else {
        return;
    };
    let read = |path: &str| vault.read(path).ok();
    let mut words = Index::default();
    let mut later = VecDeque::new();
    while let Some(ask) = later.pop_front().or_else(|| asked.recv().ok()) {
        let clock = Instant::now();
        let mut quiet = true;
        let mut found = |path: &str, text: &str, meta| {
            quiet = false;
            words.put(path, stem(split(path).1), text);
            for ask in asked.try_iter() {
                match ask {
                    Ask::Find(request) => {
                        let _ = tell.send(Found::Answer(answer(&words, &read, &request)));
                    }
                    ask => later.push_back(ask),
                }
            }
            tell.send(Found::Note(path.to_owned(), meta)).is_ok()
        };
        let end = match ask {
            Ask::Round => {
                let listed = watch.look(&mut found).ok();
                if listed == Some(true) {
                    words.retain(|path| watch.knows(path));
                }
                let took = clock.elapsed();
                Found::Round {
                    listed,
                    took,
                    quiet,
                }
            }
            Ask::One(path) => {
                watch.look_at(&path, &mut found);
                Found::One
            }
            Ask::Move(from, to, done) => {
                let moved = watch.vault().relocate(&from, &to);
                if moved.is_ok() && matches!(watch.look(&mut found), Ok(true)) {
                    words.retain(|path| watch.knows(path));
                }
                let _ = done.send(moved);
                Found::One
            }
            Ask::Find(request) => Found::Answer(answer(&words, &read, &request)),
        };
        if tell.send(end).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::note::Notes;
    use kestrel_search::Query;
    use kestrel_vault::Vault;
    use std::fs::{Permissions, create_dir, remove_dir, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn only_quiet_rounds_set_how_long_to_rest() {
        let (ask, _asked) = channel();
        let (tell, found) = channel();
        let now = Instant::now();
        let mut lookout = Lookout {
            ask,
            found,
            waiting: 4,
            rest: PAUSE,
            next: now,
        };
        for (took, quiet, rest) in [
            (5_500, false, 5),
            (460, true, 23),
            (5_500, false, 23),
            (1, true, 5),
        ] {
            let took = Duration::from_millis(took);
            let listed = Some(false);
            tell.send(Found::Round {
                listed,
                took,
                quiet,
            })
            .unwrap();
            lookout.collect(now);
            assert_eq!(lookout.next, now + Duration::from_secs(rest));
        }
        assert_eq!(lookout.pace(false), QUIET);
        assert_eq!(lookout.pace(true), ANSWER);
    }

    #[test]
    fn a_round_that_reads_a_note_is_not_quiet() {
        let folder = std::env::temp_dir().join(format!("kestrel-quiet-{}", std::process::id()));
        create_dir(&folder).unwrap();
        let folder = folder.canonicalize().unwrap();
        std::fs::write(folder.join("글.md"), "글").unwrap();
        let (ask, asked) = channel();
        let (tell, found) = channel();
        for _ in 0..2 {
            ask.send(Ask::Round).unwrap();
        }
        drop(ask);
        run(Watch::new(Vault::open(&folder).unwrap()), &asked, &tell);
        drop(tell);
        let quiet = found.iter().filter_map(|one| match one {
            Found::Round { quiet, .. } => Some(quiet),
            _ => None,
        });
        assert_eq!(quiet.collect::<Vec<_>>(), [false, true]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_search_does_not_wait_for_the_whole_index() {
        let folder = std::env::temp_dir().join(format!("kestrel-early-{}", std::process::id()));
        create_dir(&folder).unwrap();
        let folder = folder.canonicalize().unwrap();
        for name in ["가.md", "나.md"] {
            std::fs::write(folder.join(name), "같은 글").unwrap();
        }
        let (ask, asked) = channel();
        let (tell, found) = channel();
        let request = || Request {
            query: Query::parse("같은"),
            within: None,
        };
        for ask_one in [
            Ask::Round,
            Ask::Find(request()),
            Ask::One("나.md".to_owned()),
            Ask::Find(request()),
        ] {
            ask.send(ask_one).unwrap();
        }
        drop(ask);
        run(Watch::new(Vault::open(&folder).unwrap()), &asked, &tell);
        drop(tell);
        let order: Vec<String> = found
            .iter()
            .map(|one| match one {
                Found::Note(path, _) => path,
                Found::Answer(answer) => answer.count.to_string(),
                Found::One => "하나".to_owned(),
                Found::Round { .. } => "모두".to_owned(),
            })
            .collect();
        assert_eq!(order, ["1", "1", "가.md", "나.md", "모두", "나.md", "하나"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_looked_at_again() {
        let folder = std::env::temp_dir().join(format!("kestrel-lookout-{}", std::process::id()));
        create_dir(&folder).unwrap();
        let folder = folder.canonicalize().unwrap();
        let mut notes = Notes::folder(&folder).unwrap();
        let watch = Watch::new(Vault::open(&folder).unwrap());
        set_permissions(&folder, Permissions::from_mode(0o000)).unwrap();
        notes.lookout = Some(Lookout::start(watch).unwrap());
        for (mode, indexed) in [(0o000, false), (0o700, true)] {
            set_permissions(&folder, Permissions::from_mode(mode)).unwrap();
            notes.hurry();
            notes.watch(Instant::now(), true);
            let clock = Instant::now();
            while notes.lookout.as_ref().unwrap().waiting > 0 {
                assert!(clock.elapsed() < Duration::from_secs(10));
                thread::sleep(Duration::from_millis(1));
                notes.watch(Instant::now(), false);
            }
            assert_eq!(notes.indexed, indexed);
        }
        remove_dir(&folder).unwrap();
    }
}
