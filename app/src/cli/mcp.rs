use super::{Call, Error, Mode, Reply, Trouble, Wire, print};
use crate::reason::reason;
use kestrel_json::{
    jsonl::{self, Reader},
    rpc::Id,
};
use kestrel_mcp::{MAX_LINE, Server, Step};
use std::{
    collections::HashMap,
    io::{Write, stderr, stdin},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel},
    thread,
    time::{Duration, Instant},
};

const PERIOD: Duration = Duration::from_secs(60);
enum Event {
    Input(Vec<u8>),
    End,
    Connected(u64, Box<Wire>, Call),
    Done(u64, Option<Reply>),
}

fn input(send: SyncSender<Event>) {
    if let Ok(mut reader) = Reader::new(stdin().lock(), MAX_LINE) {
        loop {
            let bytes = match reader.next_line() {
                Ok(Some(line)) => line.bytes,
                Err(jsonl::Error::LineTooLong) => vec![0; MAX_LINE + 1],
                _ => break,
            };
            if send.send(Event::Input(bytes)).is_err() {
                return;
            }
        }
    }
    let _ = send.send(Event::End);
}

struct Pending {
    id: Id,
    stream: Option<UnixStream>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(stream) = &self.stream {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

pub(super) fn run(home: &Path) -> Result<(), Error> {
    let tools = Wire::connect(home, Mode::Tools)
        .map(|wire| wire.grant)
        .map_err(|trouble| {
            let why = match trouble {
                Trouble::Absent => "데몬이 떠 있지 않습니다",
                Trouble::Broken => "데몬이 답하지 않습니다",
                Trouble::Refused(refusal) => reason(refusal),
            };
            let why = format!("노트 도구에 연결하지 못했습니다. {why}");
            let _ = writeln!(stderr(), "{why}");
            why
        });
    let mut server = Server::new(env!("CARGO_PKG_VERSION"), tools);
    let (send, events) = sync_channel(16);
    let reader = send.clone();
    thread::Builder::new()
        .spawn(move || input(reader))
        .map_err(|_| Error::Daemon("cannot read stdin"))?;
    let mut pending = HashMap::<u64, Pending>::new();
    let mut serial = 0;
    let mut next = Instant::now() + PERIOD;
    loop {
        if Instant::now() >= next {
            for line in server.waiting() {
                print(&line)?
            }
            next = Instant::now() + PERIOD;
        }
        match events.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) | Ok(Event::End) => return Ok(()),
            Ok(Event::Input(bytes)) => match server.take(&bytes) {
                None => {}
                Some(Step::Send(line)) => print(&line)?,
                Some(Step::Cancel { id }) => pending.retain(|_, p| p.id != id),
                Some(Step::Call {
                    id,
                    name,
                    arguments,
                }) => {
                    serial += 1;
                    pending.insert(serial, Pending { id, stream: None });
                    let home = home.to_owned();
                    let send = send.clone();
                    thread::Builder::new()
                        .spawn(move || {
                            let event = match Wire::connect(&home, Mode::Tools) {
                                Ok(wire) => Event::Connected(
                                    serial,
                                    Box::new(wire),
                                    Call::Tool { name, arguments },
                                ),
                                Err(_) => Event::Done(serial, None),
                            };
                            let _ = send.send(event);
                        })
                        .map_err(|_| Error::Daemon("cannot connect"))?;
                }
            },
            Ok(Event::Connected(n, mut wire, call)) => {
                let Some(p) = pending.get_mut(&n) else {
                    continue;
                };
                p.stream = Some(
                    wire.interrupt_handle()
                        .map_err(|_| Error::Daemon("cannot copy socket"))?,
                );
                let send = send.clone();
                thread::Builder::new()
                    .spawn(move || {
                        let reply = wire.ask_patiently(call).ok();
                        let _ = send.send(Event::Done(n, reply));
                    })
                    .map_err(|_| Error::Daemon("cannot call"))?;
            }
            Ok(Event::Done(n, reply)) => {
                let Some(p) = pending.remove(&n) else {
                    continue;
                };
                let (text, failed) = match reply {
                    Some(Reply::Tool { text, failed }) => (text, failed),
                    _ => ("데몬이 부름을 거절했거나 연결이 끊어졌습니다".into(), true),
                };
                if let Some(line) = server.answer(p.id.clone(), &text, failed) {
                    print(&line)?
                }
            }
        }
    }
}
