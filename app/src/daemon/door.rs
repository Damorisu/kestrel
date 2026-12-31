use super::{Event, Judge, Member, Occupied, QUEUE};
use kestrel_json::jsonl::Reader;
use kestrel_proto::{
    Call, MAX_LONG_REQUEST, MAX_REQUEST, MAX_TOOL_REQUEST, Mode, Refusal, answer, read_request,
};
use kestrel_sys::peer::{Peer, identity};
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{
    Arc,
    atomic::Ordering,
    mpsc::{Receiver, SyncSender, sync_channel},
};
use std::thread;
use std::time::{Duration, Instant};

const SEATS: usize = 32;
const PATIENCE: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 5_000 });
const WRITE: Duration = Duration::from_secs(2);
const PAUSE: Duration = Duration::from_millis(100);
const MAX_GREETING: usize = 1 << 10;

fn start(name: &str, run: impl FnOnce() + Send + 'static) -> io::Result<()> {
    let builder = thread::Builder::new().name(name.to_owned());
    builder.spawn(run).map(drop)
}

pub(super) fn open(
    listener: UnixListener,
    judge: Judge,
    occupied: Occupied,
    tell: SyncSender<Event>,
) -> io::Result<()> {
    let seats = Arc::new(());
    start("door", move || {
        for id in 1.. {
            let Ok((stream, _)) = listener.accept() else {
                thread::sleep(PAUSE);
                continue;
            };
            if Arc::strong_count(&seats) > SEATS {
                continue;
            }
            let (seat, judge, tell) = (seats.clone(), judge.clone(), tell.clone());
            let occupied = occupied.clone();
            let _ = start("visit", move || {
                let _seat = seat;
                visit(id, stream, &judge, &occupied, &tell);
            });
        }
    })
}

fn greeting(mut stream: &UnixStream) -> Option<Vec<u8>> {
    let until = Instant::now() + PATIENCE;
    let mut line = Vec::new();
    while line.last() != Some(&b'\n') {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || line.len() >= MAX_GREETING {
            return None;
        }
        stream.set_read_timeout(Some(left)).ok()?;
        let mut byte = [0];
        stream.read_exact(&mut byte).ok()?;
        line.extend(byte);
    }
    stream.set_read_timeout(None).ok()?;
    Some(line)
}

fn visit(
    id: u64,
    mut stream: UnixStream,
    judge: &Judge,
    occupied: &Occupied,
    tell: &SyncSender<Event>,
) -> Option<()> {
    let peer = identity(stream.as_fd()).ok()?;
    let peer = Some(peer).filter(Peer::is_same_user)?;
    stream.set_write_timeout(Some(WRITE)).ok()?;
    let (key, call) = read_request(&greeting(&stream)?)?;
    let admitted = match call {
        Ok(Call::Hello { mode }) => judge(&peer, mode).map(|role| (mode, role)).ok_or_else(|| {
            match occupied.load(Ordering::Relaxed) {
                true => Refusal::Busy,
                false => Refusal::Stranger,
            }
        }),
        _ => Err(Refusal::Invalid),
    };
    let (mode, role) = match admitted {
        Ok(admitted) => admitted,
        Err(refusal) => {
            let _ = stream.write_all(answer(Some(key), &Err(refusal)).as_bytes());
            return tell.send(Event::Turned(refusal, peer.pid)).ok();
        }
    };
    let limit = match mode {
        Mode::Window => MAX_LONG_REQUEST,
        Mode::Command => MAX_REQUEST,
        Mode::Tools => MAX_TOOL_REQUEST,
    };
    let mut lines = Reader::new(stream.try_clone().ok()?, limit).ok()?;
    let (outbox, waiting) = sync_channel(QUEUE);
    start("write", move || write(stream, &waiting)).ok()?;
    let member = Member {
        pid: peer.pid,
        mode,
        role,
        watching: false,
        following: HashSet::new(),
        outbox,
    };
    tell.send(Event::Joined(id, key, member)).ok()?;
    while let Ok(Some(line)) = lines.next_line() {
        let Some((key, call)) = read_request(&line.bytes) else {
            break;
        };
        tell.send(Event::Called(id, key, call)).ok()?;
    }
    tell.send(Event::Left(id)).ok()
}

fn write(mut stream: UnixStream, waiting: &Receiver<Arc<str>>) {
    for line in waiting {
        if stream.write_all(line.as_bytes()).is_err() {
            break;
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
}
