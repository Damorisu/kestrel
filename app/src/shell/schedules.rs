use super::{
    Palette, Shell,
    asks::UNSURE,
    crew::KEYLIKE,
    places::{FIRST, NEW, Purpose, row},
    regions::Area,
};
use crate::daemon::now;
use kestrel_base::{
    cron::Cron,
    id::Id as Key,
    time::{Date, DateTime},
};
use kestrel_guard::mask_text;
use kestrel_proto::{
    Cadence, Call, MAX_INTERVAL, MAX_LIFETIME, MAX_RUNS, Manner, Refusal, Schedule,
    ScheduleState::{Active, Ended, Paused},
    Setup, Target, clean_instruction, clean_name,
};
use kestrel_ui::{Edit, EditState, Field, Id, Measure, Result, Role, Row};

pub(super) enum Prompt {
    Create(Box<Plan>),
    List(Vec<Key>),
    Actions(Key, bool),
    Delete(Key),
}

pub(super) struct Plan {
    target: Target,
    cadence: Option<Cadence>,
    text: String,
    max_runs: Option<u32>,
    expires_at: Option<u64>,
    step: Step,
}

enum Step {
    When,
    Text,
    Count,
    Expiry,
    Name,
}

fn clock(at: u64) -> String {
    let local = |at: u64| DateTime::local((at / 1000) as i64, 0).ok();
    let Some(then) = local(at) else {
        return String::new();
    };
    let time = format!("{:02}:{:02}", then.hour, then.minute);
    match local(now()) {
        Some(today) if today.date == then.date => time,
        _ => format!("{}월 {}일 {time}", then.date.month, then.date.day),
    }
}

pub(super) fn detail(s: &Schedule) -> String {
    let state = match s.state {
        Active => format!("다음 {}", clock(s.next_at.unwrap_or_default())),
        Paused => "멈춤".into(),
        Ended => "종료".into(),
    };
    let max = s.max_runs.map_or_else(|| "-".into(), |n| n.to_string());
    let why = s
        .last_error
        .as_ref()
        .map(|e| format!(" · {e}"))
        .unwrap_or_default();
    format!("{state} · {}/{max}{why}", s.runs)
}

fn when(s: &str, heartbeat: bool) -> Option<(Cadence, u64)> {
    let at = now();
    if heartbeat {
        for (suffix, unit) in [('m', 60000), ('h', 3600000)] {
            if let Some(n) = s.strip_suffix(suffix).and_then(|n| n.parse::<u64>().ok()) {
                let ms = n.checked_mul(unit)?;
                return (60000..=MAX_INTERVAL)
                    .contains(&ms)
                    .then_some((Cadence::Every(ms), at.saturating_add(ms)));
            }
        }
    }
    let cadence = Cadence::parse(s)?;
    let t = Cron::parse(s).ok()?.next_local((at / 1000) as i64).ok()??;
    Some((cadence, t as u64 * 1000))
}

fn expiry(s: &str) -> Option<u64> {
    let (date, time) = s.split_once(' ')?;
    let date = Date::parse(date).ok()?;
    let (h, m) = time.split_once(':')?;
    if h.len() != 2 || m.len() != 2 || !h.bytes().chain(m.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let expr = format!("{} {} {} {} *", m, h, date.day, date.month);
    let at = now();
    let t = Cron::parse(&expr)
        .ok()?
        .next_local((date.to_days() - 2) * 86400)
        .ok()??;
    let ms = t as u64 * 1000;
    (DateTime::local(t, 0).ok()?.date == date && ms > at && ms <= at + MAX_LIFETIME).then_some(ms)
}

impl Plan {
    fn new(target: Target, text: String) -> Self {
        Self {
            target,
            text,
            cadence: None,
            max_runs: None,
            expires_at: None,
            step: Step::When,
        }
    }

    fn organizes(&self) -> bool {
        matches!(&self.target, Target::Space { setup, .. } if setup.organizing.is_some())
    }
}

impl Prompt {
    pub(super) fn search(&self, s: &str, rows: &mut Vec<Row>) {
        let Self::Create(plan) = self else { return };
        let heartbeat = matches!(plan.target, Target::Agent { .. });
        let typed = match plan.step {
            Step::When => match when(s, heartbeat) {
                Some((_, at)) => row(NEW, format!("다음 {}", clock(at)), true),
                None => row(NEW, "주기를 확인하세요", false),
            },
            Step::Text | Step::Name if mask_text(s) != s => row(NEW, KEYLIKE, false),
            Step::Text => row(NEW, "다음", clean_instruction(s).is_some()),
            Step::Count | Step::Expiry if s.is_empty() => return,
            Step::Count => row(
                NEW,
                "최대 횟수 (1~10,000회)",
                s.parse::<u32>().is_ok_and(|n| (1..=MAX_RUNS).contains(&n)),
            ),
            Step::Expiry => row(NEW, "만료 시각 (YYYY-MM-DD HH:MM)", expiry(s).is_some()),
            Step::Name => row(NEW, "일정 만들기", s.is_empty() || clean_name(s).is_some()),
        };
        *rows = vec![typed];
    }
}

impl Shell {
    pub(super) fn start_schedule(&mut self, heartbeat: bool, m: &dyn Measure) -> Result<()> {
        let mut text = String::new();
        let target = if heartbeat {
            let Some(a) = self.chosen_agent() else {
                return Ok(());
            };
            if a.setup.is_plain() || a.setup.cap.is_none() {
                self.warn("토큰 상한을 먼저 정하세요");
                return Ok(());
            }
            text = "이어서 해 줘".into();
            Target::Agent { agent: a.id }
        } else {
            let fresh = self.talk().filter(|t| t.agent.is_none());
            let Some(space) = fresh.map(|t| t.space).or_else(|| self.here().map(|p| p.id)) else {
                return Ok(());
            };
            let mut setup = self.projects.choice();
            if fresh.is_none() {
                setup.notes = None;
                setup.cap = None;
            }
            if setup.is_plain() {
                self.warn("승인 없는 명령은 일정에 쓸 수 없습니다");
                return Ok(());
            }
            if let Some(t) = fresh {
                text = t.composer.text().trim().into();
            }
            if fresh.is_none() || !self.projects.manner_chosen {
                setup.manner = Manner::Reads;
            }
            setup.cap.get_or_insert(5_000_000);
            Target::Space { space, setup }
        };
        self.plan(Box::new(Plan::new(target, text)), m)
    }

    pub(super) fn schedule_setup(
        &mut self,
        space: Key,
        setup: Setup,
        text: String,
        m: &dyn Measure,
    ) -> Result<()> {
        let target = Target::Space { space, setup };
        self.plan(Box::new(Plan::new(target, text)), m)
    }

    fn plan(&mut self, p: Box<Plan>, m: &dyn Measure) -> Result<()> {
        let heartbeat = matches!(p.target, Target::Agent { .. });
        let (hint, options): (_, &[&str]) = match p.step {
            Step::When if heartbeat => ("간격(30m·1h) 또는 cron 식", &[]),
            Step::When => ("cron 식 (분 시 일 월 요일)", &[]),
            Step::Text => ("보낼 지시", &[]),
            Step::Count => ("최대 횟수", &["제한 없음", "1회", "5회", "20회", "100회"]),
            Step::Expiry => (
                "만료 시각 (YYYY-MM-DD HH:MM)",
                &["만료 없음", "24시간", "7일", "30일"],
            ),
            Step::Name => ("이름(비워도 됨)", &[]),
        };
        let rows = options
            .iter()
            .zip(FIRST..)
            .map(|(label, id)| row(Id(id), *label, true))
            .collect();
        let mut palette = Palette::new(rows, hint)?;
        if matches!(p.step, Step::Text) && !p.text.is_empty() {
            let line = p.text.replace(['\n', '\t', '\r'], " ");
            let mut state = EditState::new(&line)?;
            state.apply(Edit::SelectAll)?;
            palette.field = Field::new(Area::Field.id(), state).with_hint(hint)?;
        }
        self.ask(Purpose::Schedule(Prompt::Create(p)), palette, m)
    }

    pub(super) fn manage(&mut self, m: &dyn Measure) -> Result<()> {
        let all = &self.projects.schedules;
        if all.is_empty() {
            self.warn("일정과 하트비트가 없습니다");
            return Ok(());
        }
        let keys = all.iter().map(|s| s.id).collect();
        let rows = all
            .iter()
            .zip(FIRST..)
            .map(|(s, id)| {
                let kind = match s.target {
                    Target::Agent { .. } => "하트비트",
                    Target::Space { .. } => "일정",
                };
                Row {
                    detail: detail(s),
                    ..row(Id(id), format!("{kind} {}", s.name), true)
                }
            })
            .collect();
        self.ask(
            Purpose::Schedule(Prompt::List(keys)),
            Palette::new(rows, "일정과 하트비트")?,
            m,
        )
    }

    pub(super) fn schedule_actions(&mut self, key: Key, m: &dyn Measure) -> Result<()> {
        let Some(s) = self.projects.schedules.iter().find(|s| s.id == key) else {
            return Ok(());
        };
        let resume = s.state == Paused;
        let mut rows = Vec::new();
        if s.state != Ended {
            rows.push(row(
                Id(FIRST),
                if resume { "다시 켜기" } else { "멈추기" },
                true,
            ));
        }
        rows.push(row(NEW, "지우기", true));
        let palette = Palette::new(rows, &s.name)?;
        self.ask(Purpose::Schedule(Prompt::Actions(key, resume)), palette, m)
    }

    pub(super) fn schedule_step(
        &mut self,
        prompt: Prompt,
        chosen: Id,
        s: &str,
        m: &dyn Measure,
    ) -> Result<()> {
        let index = chosen.0.checked_sub(FIRST).map(|i| i as usize);
        let call = match prompt {
            Prompt::List(keys) => {
                return match index.and_then(|i| keys.get(i)) {
                    Some(key) => self.schedule_actions(*key, m),
                    None => Ok(()),
                };
            }
            Prompt::Actions(id, _) if chosen == NEW => {
                let rows = vec![
                    row(Id(FIRST), "그대로 두기", true),
                    row(NEW, "지우기", true),
                ];
                return self.ask(
                    Purpose::Schedule(Prompt::Delete(id)),
                    Palette::new(rows, "지울까요?")?,
                    m,
                );
            }
            Prompt::Actions(id, active) => Call::ScheduleSet { id, active },
            Prompt::Delete(id) if chosen == NEW => Call::ScheduleDelete { id },
            Prompt::Delete(_) => return Ok(()),
            Prompt::Create(mut p) => {
                let heartbeat = matches!(p.target, Target::Agent { .. });
                match p.step {
                    Step::When => {
                        p.cadence = when(s, heartbeat).map(|v| v.0);
                        p.step = if p.organizes() {
                            Step::Count
                        } else {
                            Step::Text
                        };
                        return self.plan(p, m);
                    }
                    Step::Text => {
                        if p.text.replace(['\n', '\t', '\r'], " ") != s {
                            p.text = s.into();
                        }
                        p.step = Step::Count;
                        return self.plan(p, m);
                    }
                    Step::Count => {
                        p.max_runs = match index {
                            None => s.parse().ok(),
                            Some(i) => [0, 1, 5, 20, 100].get(i).copied().filter(|n| *n != 0),
                        };
                        p.step = Step::Expiry;
                        return self.plan(p, m);
                    }
                    Step::Expiry => {
                        p.expires_at = match index {
                            None => expiry(s),
                            Some(i) => [0u64, 1, 7, 30]
                                .get(i)
                                .filter(|n| **n > 0)
                                .map(|d| now() + d * 86400000),
                        };
                        if index.is_none() && p.expires_at.is_none() {
                            self.warn("만료 시각을 확인하세요");
                            return Ok(());
                        }
                        if !heartbeat {
                            p.step = Step::Name;
                            return self.plan(p, m);
                        }
                    }
                    Step::Name => {}
                }

                let Some(cadence) = p.cadence else {
                    return Ok(());
                };
                Call::ScheduleAdd {
                    name: (!heartbeat && !s.is_empty()).then(|| s.into()),
                    target: p.target,
                    text: p.text,
                    cadence,
                    max_runs: p.max_runs,
                    expires_at: p.expires_at,
                }
            }
        };
        if self.is_pressed() {
            self.projects.ask(call)
        } else {
            self.warn(UNSURE)
        }
        Ok(())
    }

    pub(super) fn schedule_answered(&mut self, call: &Call, error: Option<Refusal>) {
        if let Some(e) = error {
            return self.warn(match e {
                Refusal::Full => "일정과 하트비트는 50개까지 만들 수 있습니다",
                Refusal::Exists => "이미 켜 둔 하트비트가 있습니다",
                Refusal::Unsaved => "일정을 저장하지 못했습니다",
                Refusal::Invalid => "주기와 만료 시각, 대상 상태를 확인하세요",
                _ => crate::reason::reason(e),
            });
        }
        let message = match call {
            Call::ScheduleAdd {
                target: Target::Agent { .. },
                ..
            } => "하트비트를 켰습니다",
            Call::ScheduleAdd { .. } => "일정을 만들었습니다",
            Call::ScheduleSet { active: true, .. } => "다시 켰습니다",
            Call::ScheduleSet { active: false, .. } => "멈췄습니다",
            _ => "지웠습니다",
        };
        self.notice = Some((Role::Focus, message.into()));
    }
}
