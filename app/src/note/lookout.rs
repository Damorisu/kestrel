use kestrel_vault::{Meta, Watch};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

const PAUSE: Duration = Duration::from_secs(5);
const REST_SHARE: u32 = 50;
const SOON: Duration = Duration::from_millis(100);
const CALM: Duration = Duration::from_secs(2);

pub(super) enum Found {
    Note(String, Option<Meta>),
    One,
    Round {
        listed: Option<bool>,
        took: Duration,
    },
}

pub(super) struct Lookout {
    ask: Sender<Option<String>>,
    found: Receiver<Found>,
    waiting: usize,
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
            next: Instant::now(),
        };
        lookout.ask(None);
        Ok(lookout)
    }

    pub(super) fn ask(&mut self, path: Option<String>) {
        self.waiting += usize::from(self.ask.send(path).is_ok());
    }

    pub(super) fn hurry(&mut self) {
        self.next = Instant::now();
    }

    pub(super) fn patrol(&mut self, now: Instant) {
        if self.waiting == 0 && now >= self.next {
            self.ask(None);
        }
    }

    pub(super) fn collect(&mut self, now: Instant) -> Vec<Found> {
        let found: Vec<_> = self.found.try_iter().collect();
        for one in &found {
            if let Found::Round { took, .. } = one {
                self.next = now + PAUSE.max(*took * REST_SHARE);
            }
            self.waiting -= usize::from(!matches!(one, Found::Note(..)));
        }
        found
    }

    pub(super) const fn pace(&self) -> Duration {
        if self.waiting > 0 { SOON } else { CALM }
    }
}

fn run(mut watch: Watch, asked: &Receiver<Option<String>>, tell: &Sender<Found>) {
    while let Ok(path) = asked.recv() {
        let clock = Instant::now();
        let mut found = |path: &str, meta| tell.send(Found::Note(path.to_owned(), meta)).is_ok();
        let end = if let Some(path) = path {
            watch.look_at(&path, &mut found);
            Found::One
        } else {
            let listed = watch.look(&mut found).ok();
            let took = clock.elapsed();
            Found::Round { listed, took }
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
    use kestrel_vault::Vault;
    use std::fs::{Permissions, create_dir, remove_dir, set_permissions};
    use std::os::unix::fs::PermissionsExt;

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
