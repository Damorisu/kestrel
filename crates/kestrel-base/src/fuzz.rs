use crate::{Error, atomic, rng::Rng};
use kestrel_sys::fs::Dir;
use std::{
    env,
    io::{Read, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

const MAX: usize = 4096;
const TIMEOUT: Duration = Duration::from_secs(2);
const SPECIAL: &[u8] = b"\0\xff\x7f\x80\"\\{}[],:0-e.\n\r ";

#[derive(Debug)]
pub struct Report {
    pub cases: u64,
    pub seed: u64,
}
#[derive(Debug)]
pub struct Failure {
    pub path: PathBuf,
    pub seed: u64,
    pub case: u64,
    pub message: String,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "seed {}, case {}, {:?}: {}",
            self.seed, self.case, self.path, self.message
        )
    }
}
impl std::error::Error for Failure {}

fn generate(rng: &mut Rng, seeds: &[&[u8]]) -> Vec<u8> {
    if seeds.is_empty() || rng.chance(1, 2) {
        let mut data = vec![0; rng.below(MAX as u64 + 1) as usize];
        rng.fill(&mut data);
        return data;
    }
    let mut data = rng.pick(seeds).copied().unwrap_or_default().to_vec();
    for _ in 0..=rng.below(8) {
        let len = data.len();
        let i = rng.below(len as u64) as usize;
        match rng.below(6) {
            0 => {
                if let Some(byte) = data.get_mut(i) {
                    *byte ^= 1 << rng.below(8)
                }
            }
            1 => {
                if let (Some(byte), Some(value)) = (data.get_mut(i), rng.pick(SPECIAL)) {
                    *byte = *value
                }
            }
            2 => {
                if len < MAX {
                    data.insert(rng.below(len as u64 + 1) as usize, rng.next_u32() as u8)
                }
            }
            op @ (3 | 4) if len > 0 => {
                let count = 1 + rng.below((len - i) as u64) as usize;
                if op == 3 {
                    data.drain(i..i + count);
                } else {
                    data.extend_from_within(i..i + count.min(MAX - len));
                }
            }
            5 => {
                if let Some(other) = rng.pick(seeds) {
                    data.extend(other.iter().take(MAX - len))
                }
            }
            _ => {}
        }
    }
    data
}

fn directory(path: &Path) -> crate::Result<Dir> {
    let absolute = std::path::absolute(path).map_err(Error::Io)?;
    let mut dir = Dir::open(Path::new("/")).map_err(Error::Sys)?;
    for component in absolute.components().skip(1) {
        let part = Path::new(component.as_os_str());
        dir = match dir.open_dir(part) {
            Err(kestrel_sys::Error::Os { errno: 2, .. }) => {
                match dir.create_dir(part) {
                    Ok(()) | Err(kestrel_sys::Error::Os { errno: 17, .. }) => {}
                    Err(e) => return Err(Error::Sys(e)),
                }
                dir.open_dir(part)
            }
            result => result,
        }
        .map_err(Error::Sys)?;
    }
    Ok(dir)
}

fn replay(path: &Path) -> crate::Result<Vec<u8>> {
    let path = std::path::absolute(path).map_err(Error::Io)?;
    let dir = Dir::open(path.parent().ok_or(Error::Invalid("parent"))?).map_err(Error::Sys)?;
    let file = dir
        .open_file(Path::new(path.file_name().ok_or(Error::Invalid("file"))?))
        .map_err(Error::Sys)?;
    let mut data = Vec::new();
    file.take(MAX as u64 + 1)
        .read_to_end(&mut data)
        .map_err(Error::Io)?;
    if data.len() > MAX {
        return Err(Error::Limit("replay"));
    }
    Ok(data)
}

enum Event {
    Start(Instant, u64, Vec<u8>),
    Finished,
    Late,
}

struct Run {
    dir: PathBuf,
    seed: u64,
}
impl Run {
    fn fail(&self, case: u64, data: &[u8], message: String, timeout: bool) -> Failure {
        let suffix = if timeout { "-timeout" } else { "" };
        let file = format!("{}-{case}{suffix}.bin", self.seed);
        let path = self.dir.join(&file);
        let saved =
            directory(&self.dir).and_then(|dir| atomic::write_new(&dir, Path::new(&file), data));
        let message = match saved {
            Ok(()) => message,
            Err(e) => format!("{message}; save failed: {e}"),
        };
        Failure {
            path,
            seed: self.seed,
            case,
            message,
        }
    }
    fn timeout(&self, case: u64, data: &[u8]) -> ! {
        let failure = self.fail(case, data, "timeout".into(), true);
        let _ = writeln!(std::io::stderr(), "{failure}");
        std::process::exit(101)
    }
    fn watch(&self, rx: mpsc::Receiver<Event>) {
        while let Ok(Event::Start(start, case, data)) = rx.recv() {
            match rx.recv_timeout(TIMEOUT.saturating_sub(start.elapsed())) {
                Ok(Event::Finished) => {}
                Ok(Event::Late) | Err(mpsc::RecvTimeoutError::Timeout) => self.timeout(case, &data),
                _ => return,
            }
        }
    }
}

fn number(key: &str) -> Result<Option<u64>, String> {
    env::var_os(key)
        .map(|v| {
            v.to_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| format!("invalid {key}"))
        })
        .transpose()
}

pub fn run<F>(name: &str, seeds: &[&[u8]], check: F) -> Result<Report, Failure>
where
    F: Fn(&[u8]) -> Result<(), String> + Sync,
{
    let error = |message: String| Failure {
        path: PathBuf::new(),
        seed: 0,
        case: 0,
        message,
    };
    if name.is_empty()
        || name.len() > 255
        || matches!(name, "." | "..")
        || name.contains(['/', '\0'])
    {
        return Err(error("invalid name".into()));
    }
    if seeds.iter().any(|s| s.len() > MAX) {
        return Err(error("seed too long".into()));
    }
    let seconds = number("KESTREL_FUZZ_SECONDS").map_err(error)?.unwrap_or(10);
    if !(1..=86400).contains(&seconds) {
        return Err(error("invalid seconds".into()));
    }
    let seed = match number("KESTREL_FUZZ_SEED").map_err(error)? {
        Some(n) => n,
        None => Rng::from_entropy()
            .map_err(|e| error(e.to_string()))?
            .next_u64(),
    };
    let dir = env::var_os("KESTREL_FUZZ_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let temp = env::temp_dir();
            temp.canonicalize().unwrap_or(temp).join("kestrel-fuzz")
        })
        .join(name);
    let run = Run { dir, seed };
    let single = env::var_os("KESTREL_FUZZ_REPLAY")
        .map(|p| replay(Path::new(&p)))
        .transpose()
        .map_err(|e| error(e.to_string()))?;
    let mut rng = Rng::from_seed(seed);
    let started = Instant::now();
    let mut cases = 0;
    let result = std::thread::scope(|scope| {
        let (tx, rx) = mpsc::sync_channel(16);
        std::thread::Builder::new()
            .spawn_scoped(scope, || run.watch(rx))
            .map_err(|e| error(e.to_string()))?;
        let stopped = |_| error("watchdog stopped".into());
        loop {
            let data = single.clone().unwrap_or_else(|| generate(&mut rng, seeds));
            let case = cases;
            cases += 1;
            let start = Instant::now();
            tx.send(Event::Start(start, case, data.clone()))
                .map_err(stopped)?;
            let outcome = catch_unwind(AssertUnwindSafe(|| check(&data)));
            if start.elapsed() >= TIMEOUT {
                tx.send(Event::Late).map_err(stopped)?;
                return Err(error("watchdog did not exit".into()));
            }
            tx.send(Event::Finished).map_err(stopped)?;
            let outcome = outcome.unwrap_or_else(|payload| {
                Err(payload
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_else(|| "panic".into()))
            });
            if let Err(message) = outcome {
                return Err(run.fail(case, &data, message, false));
            }
            if single.is_some() || started.elapsed() >= Duration::from_secs(seconds) {
                return Ok(Report { cases, seed });
            }
        }
    });
    let _ = writeln!(
        std::io::stderr(),
        "fuzz {name}: {cases} cases in {:.3}s, seed {seed}",
        started.elapsed().as_secs_f64()
    );
    result
}

#[cfg(test)]
mod tests;
