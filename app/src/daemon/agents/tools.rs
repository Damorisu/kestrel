use super::{Act, Agents, Ask, Deed, Event, Id, Judge, Value, mask_text};
use crate::{
    daemon::{
        audit, now,
        organized::{Origin, write},
        role,
        store::Store,
    },
    note::{
        Notes,
        tools::{INDEXING, MISSING, Outcome, append},
    },
};
use kestrel_json::rpc;
use kestrel_mcp::{Action, check};
use kestrel_proto::{Access, Refusal, Reply};
use kestrel_vault::Vault;
use std::{
    collections::BTreeMap,
    path::Path,
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    thread,
    time::{Duration, Instant},
};

pub(in crate::daemon) struct Client {
    pub(in crate::daemon) owner: (Id, u64),
    pub(in crate::daemon) pid: i32,
    pub(in crate::daemon) from: u64,
    pub(in crate::daemon) key: rpc::Id,
}

struct Job {
    origin: Option<Origin>,
    ticket: u64,
    folder: String,
    name: String,
    args: Value,
    until: Instant,
}

struct Worker {
    send: SyncSender<Job>,
    last: u64,
}

#[derive(Default)]
pub(in crate::daemon) struct Tools {
    connections: audit::Refusals,
    violations: audit::Refusals,
    serial: u64,
    workers: BTreeMap<String, Worker>,
    pending: BTreeMap<u64, (Client, Option<Instant>)>,
    pub(super) approvals: BTreeMap<u64, (Vault, String, String)>,
    pub(in crate::daemon) finished: Vec<(u64, rpc::Id, Reply)>,
}

fn work(root: &str, jobs: Receiver<Job>, tell: SyncSender<Event>) {
    let mut notes: Option<Notes> = None;
    loop {
        if let Some(notes) = &mut notes {
            let _ = notes.watch(Instant::now(), true);
        }
        let job = match jobs.recv_timeout(Duration::from_millis(100)) {
            Ok(job) => job,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => return,
        };
        let mut run = || {
            if Instant::now() >= job.until {
                return Err(INDEXING);
            }
            if let Some(origin) = &job.origin
                && let Action::Save { form, title, body } =
                    check(&job.name, &job.args, Access::Saves)?
            {
                return write(origin, (form, title, body));
            }
            if notes.is_none() {
                notes = Notes::folder(Path::new(root)).ok();
            }
            let notes = notes.as_mut().ok_or(MISSING)?;
            while !notes.indexed {
                if Instant::now() >= job.until {
                    return Err(INDEXING);
                }
                notes.watch(Instant::now(), true).map_err(|_| MISSING)?;
                thread::sleep(Duration::from_millis(8));
            }
            let action = check(&job.name, &job.args, Access::Adds)?;
            notes.tool(&job.folder, action, job.until)
        };
        if tell.send(Event::Note(job.ticket, run())).is_err() {
            break;
        }
    }
}

fn reply(result: Result<String, &str>) -> Reply {
    let failed = result.is_err();
    let text = result.unwrap_or_else(str::to_owned);
    Reply::Tool {
        text: mask_text(&text),
        failed,
    }
}

impl Agents {
    pub(in crate::daemon) fn owner(&self, pid: i32) -> Option<((Id, u64), Access)> {
        let running = self
            .live
            .iter()
            .filter_map(|(id, l)| Some((l.runner.process?, (*id, l.run))));
        let owner = role::provider(pid, running)?;
        let live = self.live.get(&owner.0)?;
        let agent = self.agent(owner.0).ok()?;
        if live.stopping.is_some() || live.runner.is_closed() || !agent.condition.is_busy() {
            return None;
        }
        Some((owner, agent.setup.access()?))
    }

    pub(in crate::daemon) fn refused(&mut self, pid: i32) {
        let _ = self
            .tools
            .connections
            .record(&self.audit, pid, now(), "connection");
    }

    pub(in crate::daemon) fn tool(
        &mut self,
        client: Client,
        store: &Store,
        name: String,
        args: Value,
        access: Access,
    ) -> Result<Option<Reply>, Refusal> {
        let failed = |why| Ok(Some(reply(Err(why))));
        let id = client.owner.0;
        let waiting = self
            .tools
            .pending
            .values()
            .filter(|(c, _)| c.owner.0 == id)
            .count();
        let live = self.live.get_mut(&id).ok_or(Refusal::Denied)?;
        if let Err(why) = crate::note::tools::admit(&mut live.calls, waiting) {
            return failed(why);
        }
        let action = match check(&name, &args, access) {
            Ok(action) => action,
            Err(why) => {
                let _ = self
                    .tools
                    .violations
                    .record(&self.audit, client.pid, now(), "call");
                return failed(why);
            }
        };
        self.tools.serial += 1;
        let ticket = u64::MAX - self.tools.serial;
        let agent = self.agent(id)?;
        let scope = agent.setup.notes.clone().ok_or(Refusal::Denied)?;
        let mut origin = None;
        let (deed, what) = match action {
            Action::Read(path, ..) => (Deed::Read, path),
            Action::Append(path, _) => (Deed::Write, path),
            Action::List(folder) => (Deed::Search, folder.unwrap_or(&scope.folder)),
            Action::Search(query, _) => (Deed::Search, query),
            Action::Save { form, title, .. } => {
                if !self.organized.is_open() {
                    return failed("정리 노트의 기록을 열 수 없어 저장하지 않습니다");
                }
                origin = Some(self.origin(agent, store, form)?);
                (Deed::Write, title)
            }
            Action::Agents => {
                let (_, spaces) = store.space(agent.space).ok_or(Refusal::Missing)?;
                let same = self
                    .kept
                    .iter()
                    .filter(|k| spaces.iter().any(|s| s.id == k.shown.space));
                let rows = same.enumerate().map(|(i, k)| {
                    let a = &k.shown;
                    let name = if k.named {
                        a.title.clone()
                    } else {
                        format!("에이전트 {}", i + 1)
                    };
                    format!(
                        "{}\t{}\t{}",
                        name,
                        a.setup.provider.name(),
                        a.condition.name()
                    )
                });
                let result = rows.collect::<Vec<_>>().join("\n");
                let call = format!("note-{ticket}");
                self.note(
                    id,
                    Act::Called {
                        call: call.clone(),
                        deed: Deed::Other,
                        what: name,
                    },
                    now(),
                );
                self.note(
                    id,
                    Act::Returned {
                        call,
                        text: String::new(),
                        failed: false,
                    },
                    now(),
                );
                return Ok(Some(reply(Ok(result))));
            }
        };
        let root = scope.vault;
        let tell = self.tell.clone();
        let worker = self.tools.workers.entry(root.clone()).or_insert_with(|| {
            let (send, jobs) = sync_channel(32);
            let _ = thread::Builder::new()
                .name("notes".into())
                .spawn(move || work(&root, jobs, tell));
            Worker { send, last: now() }
        });
        worker.last = now();
        let until = Instant::now() + Duration::from_secs(15);
        let what = what.to_owned();
        let job = Job {
            origin,
            ticket,
            folder: scope.folder,
            name,
            args,
            until,
        };
        if worker.send.try_send(job).is_err() {
            return failed("볼트가 바쁩니다");
        }
        self.tools.pending.insert(ticket, (client, Some(until)));
        self.note(
            id,
            Act::Called {
                call: format!("note-{ticket}"),
                deed,
                what,
            },
            now(),
        );
        Ok(None)
    }

    pub(in crate::daemon) fn completed(
        &mut self,
        ticket: u64,
        result: Result<Outcome, &'static str>,
        at: u64,
    ) {
        let Some((client, deadline)) = self.tools.pending.get_mut(&ticket) else {
            return;
        };
        let (id, run) = client.owner;
        let valid = self
            .live
            .get(&id)
            .is_some_and(|l| l.run == run && l.stopping.is_none())
            && self.kept.iter().any(|k| k.shown.id == id && k.is_busy());
        let result = if deadline.is_some_and(|d| Instant::now() >= d) {
            Err(INDEXING)
        } else if valid || deadline.is_none() {
            result
        } else {
            Err("작업이 멈췄습니다")
        };
        let result = match result {
            Ok(Outcome::Ask(vault, path, text)) => {
                let what = "노트에 덧붙이기".to_owned();
                let detail = format!("{path}\n{text}");
                *deadline = None;
                let ask = Ask {
                    id: ticket,
                    at,
                    deed: Deed::Write,
                    what,
                    detail,
                    cut: false,
                };
                self.tools.approvals.insert(ticket, (vault, path, text));
                self.enqueue(id, ask, None, at);
                return;
            }
            Ok(Outcome::Text(text)) => Ok(text),
            Ok(Outcome::Refused(why)) => {
                self.finish_tool(ticket, Err(&why));
                return;
            }
            Ok(Outcome::Saved(entry)) => {
                let told = format!(
                    "{} 초안으로 저장했습니다. 사용자가 보고 확정합니다",
                    entry.path
                );
                let added = self.organized.add(*entry);
                added
                    .map(|()| told)
                    .map_err(|_| "정리 노트의 기록을 남기지 못했습니다")
            }
            Err(why) => {
                if why == MISSING {
                    let _ = self
                        .tools
                        .violations
                        .record(&self.audit, client.pid, at, "call");
                }
                Err(why)
            }
        };
        self.finish_tool(ticket, result);
    }

    fn finish_tool(&mut self, ticket: u64, result: Result<String, &str>) {
        if let Some((client, _)) = self.tools.pending.remove(&ticket) {
            let failed = result.is_err();
            self.note(
                client.owner.0,
                Act::Returned {
                    call: format!("note-{ticket}"),
                    text: result.as_ref().err().copied().unwrap_or_default().into(),
                    failed,
                },
                now(),
            );
            self.tools
                .finished
                .push((client.from, client.key, reply(result)));
        }
    }

    pub(super) fn decide(&mut self, ticket: u64, allowed: bool, why: &str) {
        let Some((vault, path, text)) = self.tools.approvals.remove(&ticket) else {
            return;
        };
        if !allowed {
            self.finish_tool(ticket, Err(why));
            return;
        }
        let tell = self.tell.clone();
        let started = thread::Builder::new().name("append".into()).spawn(move || {
            let result = append(&vault, &path, &text);
            let _ = tell.send(Event::Note(ticket, result));
        });
        if started.is_err() {
            self.finish_tool(ticket, Err("저장하지 못했습니다"))
        }
    }

    pub(in crate::daemon) fn cancel_tools(
        &mut self,
        matches: impl Fn(&Client) -> bool,
        why: &str,
        at: u64,
    ) {
        let tickets = self
            .tools
            .pending
            .iter()
            .filter(|(_, (client, _))| matches(client))
            .map(|(&ticket, (client, deadline))| (ticket, client.owner.0, deadline.is_some()))
            .collect::<Vec<_>>();
        for (ticket, id, reading) in tickets {
            if reading {
                self.finish_tool(ticket, Err(why));
            } else if self.tools.approvals.contains_key(&ticket) {
                let _ = self.settle(id, ticket, false, Judge::End, "", at);
            }
        }
    }

    pub(in crate::daemon) fn tend_notes(&mut self, at: u64) {
        let late = self
            .tools
            .pending
            .iter()
            .filter(|(_, (_, until))| until.is_some_and(|end| Instant::now() >= end))
            .map(|(&ticket, _)| ticket)
            .collect::<Vec<_>>();
        for ticket in late {
            self.finish_tool(ticket, Err(INDEXING))
        }
        self.tools.workers.retain(|root, w| {
            at.saturating_sub(w.last) < 600_000
                && self.kept.iter().any(|k| {
                    self.live.contains_key(&k.shown.id)
                        && k.shown
                            .setup
                            .notes
                            .as_ref()
                            .is_some_and(|n| n.vault == *root)
                })
        });
    }
}
