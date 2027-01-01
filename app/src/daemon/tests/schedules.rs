use super::{
    agents::{Desk, begin, follow, refused, rests, say, told, until},
    crew::{erase, shelve},
    profiles::audited,
    *,
};
use kestrel_proto::{
    Act, Cadence, Condition, Judge, MAX_SCHEDULES, Manner, Material, Notes, Organizing, Provider,
    Schedule,
    ScheduleState::{Active, Ended, Paused},
    Setup, Target,
};

const MIN: u64 = 60_000;
const HOUR: u64 = 60 * MIN;
const DAY: u64 = 24 * HOUR;

fn setup() -> Setup {
    Setup {
        cap: Some(5000000),
        ..Setup::usual(Provider::Claude)
    }
}

fn add_call(space: Id) -> Call {
    Call::ScheduleAdd {
        name: None,
        target: Target::Space {
            space,
            setup: setup(),
        },
        cadence: Cadence::Cron("* * * * *".into()),
        text: "말해".into(),
        max_runs: None,
        expires_at: None,
    }
}

fn added(w: &mut Wire, call: Call) -> Id {
    match w.ask(call) {
        Ok(Reply::Added(id)) => id,
        other => panic!("{other:?}"),
    }
}

fn seen(w: &mut Wire) -> Overview {
    match w.ask(Call::Watch) {
        Ok(Reply::Overview(o)) => o,
        other => panic!("{other:?}"),
    }
}

fn one(w: &mut Wire) -> Schedule {
    let mut all = seen(w).schedules;
    assert_eq!(all.len(), 1);
    all.remove(0)
}

fn morning() -> u64 {
    let at = 1_800_000_000;
    let offset = kestrel_sys::time::local_offset(at).unwrap();
    let local = at + i64::from(offset);
    ((at - local.rem_euclid(86400) + 9 * 3600) * 1000) as u64
}

#[test]
fn daily_runs_end_after_two_and_sleep_catches_up_only_once() {
    let desk = Desk::new();
    let d = desk.place.start();
    let nine = morning();
    d.advance(nine - MIN);
    let mut w = desk.place.join(Mode::Window);
    let space = desk.space(&mut w);
    let mut daily = add_call(space);
    if let Call::ScheduleAdd {
        cadence,
        max_runs,
        expires_at,
        ..
    } = &mut daily
    {
        *cadence = Cadence::Cron("0 9 * * *".into());
        *max_runs = Some(2);
        *expires_at = Some(nine + DAY);
    }
    let id = added(&mut w, daily);
    assert!(seen(&mut w).agents.is_empty());
    for n in 0..2 {
        d.advance(nine + n * DAY);
        let o = seen(&mut w);
        assert_eq!(o.agents.len(), n as usize + 1);
        assert_eq!(o.schedules[0].runs, n as u32 + 1);
        rests(
            &mut w,
            o.schedules[0].last_agent.unwrap(),
            Condition::Resting,
        );
    }
    assert_eq!(one(&mut w).state, Ended);
    w.ask(Call::ScheduleDelete { id }).unwrap();
    let mut hourly = add_call(space);
    for expires in [Some(nine + 2 * DAY + HOUR), None] {
        if let Call::ScheduleAdd {
            cadence,
            expires_at,
            ..
        } = &mut hourly
        {
            *cadence = Cadence::Cron("0 * * * *".into());
            *expires_at = expires;
        }
        d.advance(nine + 2 * DAY - MIN);
        let id = added(&mut w, hourly.clone());
        d.advance(nine + 2 * DAY + 3 * HOUR + 15 * MIN);
        let s = one(&mut w);
        if expires.is_some() {
            assert_eq!((s.state, s.runs), (Ended, 0));
        } else {
            assert_eq!((s.next_at, s.runs), (Some(nine + 2 * DAY + 4 * HOUR), 1));
        }
        w.ask(Call::ScheduleDelete { id }).unwrap();
    }
    assert!(audited(&desk).contains("schedule.run"));
    d.stop();
}

#[test]
fn heartbeat_only_counts_idle_turns_and_tracks_its_target() {
    for cadence in [Cadence::Every(30 * MIN), Cadence::Cron("* * * * *".into())] {
        let desk = Desk::new();
        let d = desk.place.start();
        d.advance(morning());
        let mut w = desk.place.join(Mode::Window);
        let space = desk.space(&mut w);
        let agent = added(&mut w, begin(space, setup(), "말해"));
        rests(&mut w, agent, Condition::Resting);
        let beat = Call::ScheduleAdd {
            name: None,
            target: Target::Agent { agent },
            cadence,
            text: "다시 말해".into(),
            max_runs: None,
            expires_at: None,
        };
        let id = added(&mut w, beat.clone());
        assert_eq!(refused(w.ask(beat)), Refusal::Exists);
        d.advance(one(&mut w).next_at);
        assert_eq!(one(&mut w).runs, 1);
        rests(&mut w, agent, Condition::Resting);
        assert!(follow(&mut w, agent).contains(&told("다시 말해")));
        say(&mut w, agent, "물어").unwrap();
        until(&mut w, agent, |a| !a.asks.is_empty());
        d.advance(one(&mut w).next_at);
        assert_eq!(one(&mut w).runs, 1);
        rests(&mut w, agent, Condition::Resting);
        assert!(follow(&mut w, agent).iter().any(|act| matches!(
            act,
            Act::Settled {
                judge: Judge::Time,
                allowed: false,
                ..
            }
        )));
        say(&mut w, agent, "버텨").unwrap();
        rests(&mut w, agent, Condition::Working);
        d.advance(one(&mut w).next_at);
        assert_eq!(one(&mut w).runs, 1);
        w.ask(Call::Halt { id: agent }).unwrap();
        rests(&mut w, agent, Condition::Stopped);
        assert_eq!(one(&mut w).state, Paused);
        assert_eq!(
            refused(w.ask(Call::ScheduleSet { id, active: true })),
            Refusal::Invalid
        );
        shelve(&mut w, agent);
        assert_eq!(erase(&mut w, agent), Ok(Reply::Done));
        assert!(seen(&mut w).schedules.is_empty());
        d.stop();
    }
}

#[test]
fn heartbeat_pauses_on_loss_of_cap_budget_archive_or_failure() {
    for action in ["cap", "spent", "archive", "failure"] {
        let desk = Desk::new();
        let d = desk.place.start();
        let mut w = desk.place.join(Mode::Window);
        let space = desk.space(&mut w);
        let agent = added(&mut w, begin(space, setup(), "말해"));
        rests(&mut w, agent, Condition::Resting);
        added(
            &mut w,
            Call::ScheduleAdd {
                name: None,
                target: Target::Agent { agent },
                cadence: Cadence::Every(MIN),
                text: "말해".into(),
                max_runs: None,
                expires_at: None,
            },
        );
        match action {
            "failure" => {
                say(&mut w, agent, "죽어").unwrap();
                rests(&mut w, agent, Condition::Failed);
            }
            "archive" => {
                w.ask(Call::Shelve {
                    id: agent,
                    archived: true,
                })
                .unwrap();
            }
            _ => {
                w.ask(Call::Cap {
                    id: agent,
                    cap: (action == "spent").then_some(1),
                })
                .unwrap();
            }
        }
        assert_eq!(one(&mut w).state, Paused);
        d.stop();
    }
}

#[test]
fn missing_folder_pauses_after_three_failures_and_removal_cleans_up() {
    let desk = Desk::new();
    let d = desk.place.start();
    d.advance(morning());
    let mut w = desk.place.join(Mode::Window);
    let space = desk.space(&mut w);
    added(&mut w, add_call(space));
    fs::remove_dir(&desk.folder).unwrap();
    for n in 1..=3 {
        d.advance(one(&mut w).next_at);
        assert_eq!(one(&mut w).failures, n);
    }
    let s = one(&mut w);
    assert_eq!((s.runs, s.state), (0, Paused));
    let id = seen(&mut w).projects[0].id;
    w.ask(Call::Remove { id }).unwrap();
    assert!(seen(&mut w).schedules.is_empty());
    d.stop();
}

#[test]
fn only_the_window_enables_and_only_active_schedules_keep_the_daemon() {
    let desk = Desk::new();
    let d = desk.place.start();
    d.advance(morning());
    let mut w = desk.place.join(Mode::Window);
    let space = desk.space(&mut w);
    let call = add_call(space);
    let id = added(&mut w, call.clone());
    drop(w);
    thread::sleep(REST + Duration::from_millis(300));
    let mut client = desk.place.join(Mode::Command);
    let resume = Call::ScheduleSet { id, active: true };
    for forbidden in [call, resume.clone(), Call::ScheduleDelete { id }] {
        assert_eq!(refused(client.ask(forbidden)), Refusal::Denied);
    }
    client.ask(Call::ScheduleSet { id, active: false }).unwrap();
    d.advance(morning() + 2 * MIN);
    assert!(seen(&mut client).agents.is_empty());
    let mut w = desk.place.join(Mode::Window);
    w.ask(resume).unwrap();
    let s = one(&mut w);
    assert_eq!((s.state, s.next_at), (Active, Some(morning() + 3 * MIN)));
    w.ask(Call::ScheduleDelete { id }).unwrap();
    drop(w);
    drop(client);
    thread::sleep(REST + Duration::from_secs(1));
    assert!(d.1.as_ref().unwrap().is_finished());
    d.stop();
}

#[test]
fn saved_schedules_skip_downtime_and_damaged_files_are_read_only() {
    let desk = Desk::new();
    let d = desk.place.start();
    d.advance(100);
    let mut w = desk.place.join(Mode::Window);
    let space = desk.space(&mut w);
    let id = added(&mut w, add_call(space));
    drop(w);
    d.stop();
    let file = desk.place.0.join(".kestrel/state/schedules.json");
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let d = desk.place.start();
    let mut w = desk.place.join(Mode::Window);
    let s = one(&mut w);
    assert_eq!((s.id, s.runs), (id, 0));
    assert!(s.next_at.unwrap() > MIN);
    drop(w);
    d.stop();
    fs::write(&file, "bad").unwrap();
    let d = desk.place.start();
    let mut w = desk.place.join(Mode::Window);
    assert_eq!(refused(w.ask(add_call(space))), Refusal::Unsaved);
    assert_eq!(fs::read_to_string(file).unwrap(), "bad");
    d.stop();
}

#[test]
fn schedule_policy_and_total_limit() {
    let desk = Desk::new();
    let d = desk.place.start();
    d.advance(morning());
    let mut w = desk.place.join(Mode::Window);
    let space = desk.space(&mut w);
    for kind in ["secret", "name", "plain", "cap", "expire"] {
        let mut call = add_call(space);
        if let Call::ScheduleAdd {
            name,
            text,
            target: Target::Space { setup, .. },
            expires_at,
            ..
        } = &mut call
        {
            let secret = "ghp_0123456789abcdef";
            match kind {
                "secret" => *text = secret.into(),
                "name" => *name = Some(secret.into()),
                "plain" => {
                    *setup = Setup::usual(Provider::Plain);
                    setup.command = Some("ls".into());
                }
                "cap" => setup.cap = None,
                _ => *expires_at = Some(morning() + 1),
            }
        }
        assert_eq!(refused(w.ask(call)), Refusal::Invalid);
    }
    for _ in 0..MAX_SCHEDULES {
        added(&mut w, add_call(space));
    }
    assert_eq!(refused(w.ask(add_call(space))), Refusal::Full);
    d.stop();
    let d = desk.place.start_with(|_| Some(Role::Tool));
    let mut w = desk.place.join(Mode::Window);
    for call in [
        add_call(space),
        Call::ScheduleSet {
            id: space,
            active: true,
        },
        Call::ScheduleDelete { id: space },
    ] {
        assert_eq!(refused(w.ask(call)), Refusal::Denied);
    }
    d.stop();
}

#[test]
fn a_scheduled_request_expires_without_a_window_answer() {
    let desk = Desk::new();
    let d = desk.place.start();
    d.advance(morning());
    let mut w = desk.place.join(Mode::Window);
    let mut call = add_call(desk.space(&mut w));
    if let Call::ScheduleAdd { text, max_runs, .. } = &mut call {
        *text = "물어".into();
        *max_runs = Some(1);
    }
    added(&mut w, call);
    d.advance(one(&mut w).next_at);
    let agent = one(&mut w).last_agent.unwrap();
    let a = until(&mut w, agent, |a| !a.asks.is_empty());
    d.advance(a.asks[0].at + 1999);
    assert_eq!(seen(&mut w).agents[0].asks, a.asks);
    d.advance(a.asks[0].at + 2000);
    rests(&mut w, agent, Condition::Resting);
    assert!(follow(&mut w, agent).iter().any(|act| matches!(
        act,
        Act::Settled {
            judge: Judge::Time,
            allowed: false,
            ..
        }
    )));
    d.stop();
}

#[test]
fn recent_notes_are_organized_on_time() {
    let desk = Desk::new();
    let vault = desk.place.folder("볼트");
    let daemon = desk.place.start();
    let nine = morning();
    daemon.advance(nine - MIN);
    let mut w = desk.place.join(Mode::Window);
    let space = desk.space(&mut w);
    let from = |from: Material| Setup {
        notes: Some(Notes {
            vault: vault.clone(),
            folder: String::new(),
            adds: false,
        }),
        manner: Manner::Reads,
        organizing: Some(Organizing {
            from,
            forms: Vec::new(),
        }),
        ..setup()
    };
    let mut call = add_call(space);
    if let Call::ScheduleAdd {
        target, text, name, ..
    } = &mut call
    {
        let setup = from(Material::Folder("모임".into()));
        *target = Target::Space { space, setup };
        *text = "모임 정리하기, 말해".into();
        *name = Some("모임 정리".into());
    }
    added(&mut w, call);
    daemon.advance(nine);
    let settled = |w: &mut Wire, runs: u32, agents: usize| {
        let start = Instant::now();
        loop {
            let o = seen(w);
            if o.schedules[0].runs == runs && o.agents.len() == agents {
                return o;
            }
            assert!(start.elapsed() < super::agents::LONGEST, "{o:?}");
            thread::sleep(Duration::from_millis(20));
        }
    };
    let o = settled(&mut w, 1, 0);
    assert_eq!(o.schedules[0].last_agent, None);
    let folder = Path::new(&vault).join("모임");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("하나.md"), "첫째 글\n").unwrap();
    thread::sleep(Duration::from_millis(300));
    daemon.advance(nine + MIN);
    let o = settled(&mut w, 2, 1);
    assert_eq!(
        (o.schedules[0].failures, &o.schedules[0].last_error),
        (0, &None)
    );
    assert_eq!(o.schedules[0].last_agent, Some(o.agents[0].id));
    assert!(o.agents[0].setup.organizing.is_some());
    rests(&mut w, o.agents[0].id, Condition::Resting);
    let heard = desk.read("heard");
    assert!(heard.contains("첫째 글") && heard.contains("너는 노트를 정리하는 담당이다."));
    let (agent, schedule) = (o.agents[0].id, o.schedules[0].id);
    w.ask(Call::ScheduleDelete { id: schedule }).unwrap();
    daemon.advance(nine + 60 * MIN);
    desk.ends();
    let place = Path::new(&desk.folder).join("where");
    fs::remove_file(&place).unwrap();
    added(
        &mut w,
        Call::ScheduleAdd {
            name: None,
            target: Target::Agent { agent },
            cadence: Cadence::Every(30 * MIN),
            text: "또 말해".into(),
            max_runs: None,
            expires_at: None,
        },
    );
    daemon.advance(one(&mut w).next_at);
    rests(&mut w, agent, Condition::Resting);
    assert!(desk.read("heard").contains("또 말해"));
    assert!(desk.read("where").ends_with("/.kestrel/desk"));
    drop(w);
    daemon.stop();
}

#[test]
fn a_schedule_stops_once_the_talk_it_organizes_is_gone() {
    let desk = Desk::new();
    let vault = desk.place.folder("볼트");
    let daemon = desk.place.start();
    daemon.advance(morning());
    let mut w = desk.place.join(Mode::Window);
    let space = desk.space(&mut w);
    let agent = added(&mut w, begin(space, setup(), "말해"));
    rests(&mut w, agent, Condition::Resting);
    let mut call = add_call(space);
    if let Call::ScheduleAdd { target, .. } = &mut call {
        let setup = Setup {
            notes: Some(Notes {
                vault,
                folder: String::new(),
                adds: false,
            }),
            manner: Manner::Reads,
            organizing: Some(Organizing {
                from: Material::Agent(agent),
                forms: Vec::new(),
            }),
            ..setup()
        };
        *target = Target::Space { space, setup };
    }
    added(&mut w, call.clone());
    daemon.advance(one(&mut w).next_at);
    assert_eq!((one(&mut w).runs, one(&mut w).failures), (1, 0));
    shelve(&mut w, agent);
    assert_eq!(erase(&mut w, agent), Ok(Reply::Done));
    let stopped = one(&mut w);
    assert_eq!((stopped.state, stopped.runs), (Paused, 1));
    assert_eq!(
        stopped.last_error.as_deref(),
        Some("정리할 대화를 지웠습니다")
    );
    assert_eq!(refused(w.ask(call)), Refusal::Invalid);
    drop(w);
    daemon.stop();
}

#[test]
fn a_turn_that_could_not_be_organized_is_not_counted() {
    let desk = Desk::new();
    let vault = desk.place.folder("볼트");
    let daemon = desk.place.start();
    daemon.advance(morning());
    let mut w = desk.place.join(Mode::Window);
    let space = desk.space(&mut w);
    let mut call = add_call(space);
    if let Call::ScheduleAdd {
        target, max_runs, ..
    } = &mut call
    {
        let setup = Setup {
            notes: Some(Notes {
                vault: vault.clone(),
                folder: String::new(),
                adds: false,
            }),
            manner: Manner::Reads,
            organizing: Some(Organizing {
                from: Material::Folder("모임".into()),
                forms: Vec::new(),
            }),
            ..setup()
        };
        *target = Target::Space { space, setup };
        *max_runs = Some(1);
    }
    let id = added(&mut w, call);
    fs::remove_dir(&vault).unwrap();
    for failures in 1..=3 {
        daemon.advance(one(&mut w).next_at);
        let start = Instant::now();
        while one(&mut w).failures < failures {
            assert!(start.elapsed() < super::agents::LONGEST);
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(one(&mut w).runs, 0);
    }
    assert_eq!(one(&mut w).state, Paused);
    drop(w);
    daemon.stop();
    let daemon = desk.place.start();
    let mut w = desk.place.join(Mode::Window);
    assert_eq!((one(&mut w).id, one(&mut w).failures), (id, 3));
    drop(w);
    daemon.stop();
}
