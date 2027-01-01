use super::{
    Agents, Condition, Cry, Daemon, Dir, Duration, Key, Order, Store, Words,
    audit::record_schedule, is_sound, now, store,
};
use kestrel_base::cron::Cron;
use kestrel_guard::mask_text;
use kestrel_json::rpc;
use kestrel_proto::{
    Cadence, Call, MAX_LIFETIME, MAX_SCHEDULES, Material, Refusal, Reply, Schedule,
    ScheduleState::{Active, Ended, Paused},
    Target, clean_name, decode_schedules, encode_schedules,
};

const FILE: &str = "schedules.json";
const LIST: &str = "schedules";
const MAX_FAILURES: u8 = 3;
const SCHEDULE_POLL: Duration = Duration::from_secs(30);
pub(super) const TIMER: u64 = u64::MAX;

enum Fired {
    Not,
    Later,
    Agent(Key),
}

pub(super) struct Schedules {
    dir: Dir,
    pub(super) all: Vec<Schedule>,
    writable: bool,
    dirty: bool,
}

fn next(c: &Cadence, at: u64, offset: impl Fn(i64) -> kestrel_base::Result<i32>) -> Option<u64> {
    match c {
        Cadence::Every(ms) => Some(at.saturating_add(*ms)),
        Cadence::Cron(expr) => {
            let t = Cron::parse(expr)
                .ok()?
                .next_after((at / 1000) as i64, offset)
                .ok()??;
            u64::try_from(t).ok()?.checked_mul(1000)
        }
    }
}

fn advance(s: &mut Schedule, at: u64) {
    s.next_at = None;
    if s.max_runs.is_none_or(|n| s.runs < n) && s.expires_at.is_none_or(|e| at < e) {
        s.next_at = next(&s.cadence, at, |t| {
            kestrel_sys::time::local_offset(t).map_err(kestrel_base::Error::Sys)
        })
        .filter(|n| s.expires_at.is_none_or(|e| *n <= e));
    }
    s.state = if s.next_at.is_some() { Active } else { Ended };
}

fn pause(s: &mut Schedule, why: &str) {
    s.state = Paused;
    s.next_at = None;
    s.last_error = Some(why.into());
}

fn fail(s: &mut Schedule, error: Refusal, at: u64) {
    s.failures = s.failures.saturating_add(1);
    s.last_error = Some(crate::reason::reason(error).into());
    s.last_at = Some(at);
}

fn due(s: &Schedule, at: u64) -> bool {
    s.state == Active && s.next_at.is_some_and(|t| t <= at)
}

fn tick(
    s: &mut Schedule,
    at: u64,
    run: impl FnOnce(&Schedule) -> Result<Fired, Refusal>,
) -> &'static str {
    if s.expires_at.is_some_and(|e| at > e) {
        advance(s, at);
        return "schedule.end";
    }
    let action = match run(s) {
        Ok(Fired::Not) => "schedule.skip",
        Ok(fired) => {
            s.runs = s.runs.saturating_add(1);
            s.last_at = Some(at);
            s.last_agent = None;
            if let Fired::Agent(id) = fired {
                s.last_agent = Some(id);
                s.failures = 0;
                s.last_error = None;
            }
            "schedule.run"
        }
        Err(error) => {
            fail(s, error, at);
            "schedule.fail"
        }
    };
    if s.failures >= MAX_FAILURES {
        s.state = Paused;
        s.next_at = None;
    } else {
        advance(s, at);
    }
    action
}

fn safe(s: &Schedule) -> bool {
    mask_text(&s.text) == s.text
        && mask_text(&s.name) == s.name
        && match &s.target {
            Target::Space { setup, .. } => {
                is_sound(setup) && !setup.is_plain() && setup.cap.is_some()
            }
            Target::Agent { .. } => true,
        }
}

fn read(dir: &Dir) -> Option<Vec<Schedule>> {
    match store::load(dir, FILE)? {
        None => Some(Vec::new()),
        Some(value) => {
            let all = decode_schedules(value.get(LIST)?)?;
            all.iter()
                .all(|s| safe(s) && s.last_error.as_ref().is_none_or(|e| mask_text(e) == *e))
                .then_some(all)
        }
    }
}

impl Schedules {
    pub(super) fn open(dir: Dir, at: u64) -> Self {
        let saved = read(&dir);
        let mut list = Self {
            dir,
            writable: saved.is_some(),
            all: saved.unwrap_or_default(),
            dirty: false,
        };
        for s in &mut list.all {
            if due(s, at) {
                advance(s, at);
                list.dirty = true;
            }
        }
        list
    }

    pub(super) fn active(&self) -> u64 {
        self.all.iter().filter(|s| s.state == Active).count() as u64
    }

    pub(super) fn rest(&self, at: u64) -> Duration {
        self.all
            .iter()
            .filter_map(|s| s.next_at)
            .min()
            .map_or(Duration::MAX, |n| {
                Duration::from_millis(n.saturating_sub(at)).min(SCHEDULE_POLL)
            })
    }

    fn write(&self, list: &[Schedule]) -> Result<(), Refusal> {
        if !self.writable {
            return Err(Refusal::Unsaved);
        }
        store::save(&self.dir, FILE, [(LIST, encode_schedules(list))]).ok_or(Refusal::Unsaved)
    }

    pub(super) fn save(&mut self) -> bool {
        if self.dirty && self.write(&self.all).is_err() {
            return false;
        }
        self.dirty = false;
        true
    }
}

fn blocked(
    target: &Target,
    store: &Store,
    agents: &Agents,
) -> Result<Option<&'static str>, Refusal> {
    match target {
        Target::Space { space, setup } => {
            let (space, _) = store.space(*space).ok_or(Refusal::Missing)?;
            let from = setup.organizing.as_ref().map(|one| &one.from);
            let gone = matches!(from, Some(Material::Agent(id)) if agents.agent(*id).is_err());
            Ok(if space.archived {
                Some("보관한 작업 공간입니다")
            } else {
                gone.then_some("정리할 대화를 지웠습니다")
            })
        }
        Target::Agent { agent } => {
            let a = agents.agent(*agent)?;
            Ok(if a.archived {
                Some("보관한 에이전트입니다")
            } else if a.setup.is_plain() || a.setup.cap.is_none() {
                Some("토큰 상한을 먼저 정하세요")
            } else if a.is_spent() {
                Some("토큰 상한에 닿았습니다")
            } else if matches!(a.condition, Condition::Stopped | Condition::Failed) {
                Some("에이전트가 멈췄습니다")
            } else {
                None
            })
        }
    }
}

impl Daemon {
    pub(super) fn change_schedule(&mut self, call: Call, at: u64) -> Result<Reply, Refusal> {
        if !self.schedules.writable {
            return Err(Refusal::Unsaved);
        }
        let mut list = self.schedules.all.clone();
        let delete = matches!(call, Call::ScheduleDelete { .. });
        let (mut s, action, reply) = match call {
            Call::ScheduleAdd {
                name,
                target,
                cadence,
                text,
                max_runs,
                expires_at,
            } => {
                if list.len() >= MAX_SCHEDULES {
                    return Err(Refusal::Full);
                }
                if expires_at.is_some_and(|e| e <= at || e - at > MAX_LIFETIME) {
                    return Err(Refusal::Invalid);
                }
                let name = name.unwrap_or_else(|| {
                    text.lines()
                        .next()
                        .unwrap_or_default()
                        .replace('\t', " ")
                        .chars()
                        .take(60)
                        .collect::<String>()
                        .trim()
                        .into()
                });
                let id = Key::new().map_err(|_| Refusal::Unsaved)?;
                let s = Schedule {
                    id,
                    name,
                    target,
                    cadence,
                    text,
                    max_runs,
                    expires_at,
                    state: Active,
                    runs: 0,
                    failures: 0,
                    created: at,
                    next_at: None,
                    last_at: None,
                    last_agent: None,
                    last_error: None,
                };
                (s, "schedule.add", Reply::Added(id))
            }
            Call::ScheduleSet { id, .. } | Call::ScheduleDelete { id } => {
                let pos = list
                    .iter()
                    .position(|s| s.id == id)
                    .ok_or(Refusal::Missing)?;
                let mut s = list.remove(pos);
                let action = match call {
                    Call::ScheduleDelete { .. } => "schedule.delete",
                    Call::ScheduleSet { active: true, .. } if s.state == Paused => {
                        s.state = Active;
                        "schedule.resume"
                    }
                    Call::ScheduleSet { active: false, .. } if s.state == Active => {
                        s.state = Paused;
                        s.next_at = None;
                        "schedule.pause"
                    }
                    _ => return Err(Refusal::Invalid),
                };
                (s, action, Reply::Done)
            }
            _ => return Err(Refusal::Invalid),
        };
        if !delete && s.state == Active {
            if !safe(&s)
                || clean_name(&s.name) != Some(&s.name)
                || blocked(&s.target, &self.store, &self.agents)?.is_some()
            {
                return Err(Refusal::Invalid);
            }
            if matches!(s.target, Target::Agent { .. })
                && list
                    .iter()
                    .any(|other| other.state == Active && other.target == s.target)
            {
                return Err(Refusal::Exists);
            }
            advance(&mut s, at);
            if s.state != Active {
                return Err(Refusal::Invalid);
            }
            s.failures = 0;
            s.last_error = None;
        }
        record_schedule(&self.agents.audit, &s, action, at).ok_or(Refusal::Unsaved)?;
        if delete {
            let asker = (TIMER, rpc::Id::Str(s.id.to_string()));
            self.agents.tools.forget(|one, _| *one == asker);
        } else {
            list.push(s);
        }
        self.schedules.write(&list)?;
        self.schedules.all = list;
        Ok(reply)
    }

    pub(super) fn clean_schedules(&mut self) {
        let schedules = &mut self.schedules;
        schedules.all.retain_mut(|s| {
            let (action, keep) = match blocked(&s.target, &self.store, &self.agents) {
                Err(_) => ("schedule.delete", false),
                Ok(Some(why)) if s.state == Active => {
                    pause(s, why);
                    ("schedule.pause", true)
                }
                _ => return true,
            };
            let _ = record_schedule(&self.agents.audit, s, action, now());
            schedules.dirty = true;
            keep
        });
    }

    pub(super) fn gathered(&mut self, key: &rpc::Id, begun: Result<Reply, Refusal>, at: u64) {
        let mut all = self.schedules.all.iter_mut();
        let own = |s: &&mut Schedule| *key == rpc::Id::Str(s.id.to_string());
        let Some(s) = all.find(own) else {
            return;
        };
        match begun {
            Err(error) if error != Refusal::Missing => {
                s.runs = s.runs.saturating_sub(1);
                fail(s, error, at);
                if s.failures >= MAX_FAILURES {
                    s.state = Paused;
                    s.next_at = None;
                } else if s.state == Ended {
                    advance(s, at);
                }
                let _ = record_schedule(&self.agents.audit, s, "schedule.fail", at);
            }
            begun => {
                if let Ok(Reply::Added(id)) = begun {
                    s.last_agent = Some(id);
                }
                s.failures = 0;
                s.last_error = None;
            }
        }
        self.schedules.dirty = true;
    }

    pub(super) fn tick_schedules(&mut self, at: u64) {
        self.clean_schedules();
        let mut ready = false;
        for s in self.schedules.all.iter_mut().filter(|s| due(s, at)) {
            let action = tick(s, at, |s| match &s.target {
                Target::Space { space, setup } => {
                    let folder = &self.store.space(*space).ok_or(Refusal::Missing)?.0.path;
                    let order = Order {
                        space: *space,
                        setup: setup.clone(),
                        text: s.text.clone(),
                        attached: Vec::new(),
                        kin: None,
                    };
                    if setup.organizing.is_some() {
                        let asker = (TIMER, rpc::Id::Str(s.id.to_string()));
                        return match self.agents.gather(asker, order, folder, at) {
                            Ok(Some(Reply::Added(id))) => Ok(Fired::Agent(id)),
                            Ok(_) | Err(Refusal::Missing) => Ok(Fired::Later),
                            Err(error) => Err(error),
                        };
                    }
                    let id = self.agents.run(order, folder, at)?;
                    ready = true;
                    Ok(Fired::Agent(id))
                }
                Target::Agent { agent } => {
                    let a = self.agents.agent(*agent)?;
                    if a.condition != Condition::Resting || a.away || !a.asks.is_empty() {
                        return Ok(Fired::Not);
                    }
                    let folder = self.agents.seat(*agent, &self.store)?;
                    self.agents
                        .say(*agent, &folder, Words::new(s.text.clone(), &[])?, at)?;
                    Ok(Fired::Agent(*agent))
                }
            });
            let _ = record_schedule(&self.agents.audit, s, action, at);
            if s.state == Paused {
                let _ = record_schedule(&self.agents.audit, s, "schedule.pause", at);
            }
            self.schedules.dirty = true;
        }
        if ready {
            self.cry(Cry::Ready);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    const MIN: u64 = 60_000;

    fn sample() -> Schedule {
        let id = Key::new().unwrap();
        Schedule {
            id,
            name: "아침".into(),
            text: "계속".into(),
            target: Target::Agent { agent: id },
            cadence: Cadence::Every(MIN),
            runs: 0,
            max_runs: Some(2),
            expires_at: None,
            created: 0,
            last_at: None,
            last_agent: None,
            last_error: None,
            failures: 0,
            state: Active,
            next_at: Some(MIN),
        }
    }

    #[test]
    fn sleeping_skips_to_one_turn_and_expiry_includes_the_last_instant() {
        let mut s = sample();
        assert!(!due(&s, MIN - 1));
        tick(&mut s, 30 * MIN, |s| Ok(Fired::Agent(s.id)));
        assert_eq!((s.runs, s.next_at), (1, Some(31 * MIN)));
        s.expires_at = s.next_at;
        let mut late = s.clone();
        tick(&mut s, 31 * MIN, |s| Ok(Fired::Agent(s.id)));
        assert_eq!((s.state, s.runs, s.next_at), (Ended, 2, None));
        tick(&mut late, 31 * MIN + 1, |_| panic!());
        assert_eq!((late.state, late.runs), (Ended, 1));
        let mut s = sample();
        s.expires_at = Some(MIN + 1);
        tick(&mut s, MIN, |_| Ok(Fired::Not));
        assert_eq!((s.state, s.runs), (Ended, 0));
    }

    #[test]
    fn skips_cost_nothing_and_success_resets_failures() {
        let mut s = sample();
        tick(&mut s, MIN, |_| Ok(Fired::Not));
        assert_eq!((s.runs, s.failures, s.next_at), (0, 0, Some(2 * MIN)));
        tick(&mut s, 2 * MIN, |_| Err(Refusal::Unusable));
        tick(&mut s, 3 * MIN, |s| Ok(Fired::Agent(s.id)));
        assert_eq!((s.runs, s.failures, s.last_error.clone()), (1, 0, None));
        for n in 4..=6 {
            tick(&mut s, n * MIN, |_| Err(Refusal::Unusable));
        }
        assert_eq!(
            (s.runs, s.failures, s.state, s.next_at),
            (1, 3, Paused, None)
        );
        s.failures = 0;
        advance(&mut s, 10 * MIN);
        assert_eq!(s.next_at, Some(11 * MIN));
        tick(&mut s, 11 * MIN, |s| Ok(Fired::Agent(s.id)));
        assert_eq!((s.runs, s.state), (2, Ended));
    }

    #[test]
    fn cron_uses_wall_time_and_intervals_use_elapsed_time() {
        let hour = 60 * MIN;
        let spring = |t| Ok(if t < 7200 { 0 } else { 3600 });
        let fall = |t| Ok(if t < 3600 { 3600 } else { 0 });
        let cron = |s: &str| Cadence::Cron(s.into());
        assert_eq!(
            next(&cron("30 2 * * *"), 0, spring),
            Some(25 * hour + 30 * MIN)
        );
        let repeated = cron("30 1 * * *");
        assert_eq!(next(&repeated, 0, fall), Some(30 * MIN));
        assert_eq!(next(&repeated, 30 * MIN, fall), Some(25 * hour + 30 * MIN));
        assert_eq!(
            next(&Cadence::Every(30 * MIN), 45 * MIN, fall),
            Some(75 * MIN)
        );
        assert_eq!(
            next(&cron("0 * * * *"), 12 * hour + 15 * MIN, |_| Ok(0)),
            Some(13 * hour)
        );
    }

    #[test]
    fn restart_skips_missed_turns_and_preserves_invalid_files() {
        let place = crate::daemon::tests::Place::new();
        let path = &place.0;
        let file = path.join(FILE);
        let open = |at| Schedules::open(Dir::open(path).unwrap(), at);
        let mut list = open(0);
        list.all.push(sample());
        list.dirty = true;
        assert!(list.save());
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(open(MIN - 1).all, list.all);
        let s = open(20 * MIN).all.remove(0);
        assert_eq!((s.runs, s.next_at), (0, Some(21 * MIN)));
        for bad in [
            "{",
            r#"{"version":2,"schedules":[]}"#,
            r#"{"version":1,"schedules":[{}]}"#,
        ] {
            fs::write(&file, bad).unwrap();
            let list = open(0);
            assert!(list.all.is_empty());
            assert_eq!(list.write(&[]), Err(Refusal::Unsaved));
            assert_eq!(fs::read_to_string(&file).unwrap(), bad);
        }
    }
}
