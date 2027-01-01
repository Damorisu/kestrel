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

pub(super) fn detail(schedule: &Schedule) -> String {
    let state = match schedule.state {
        Active => format!("다음 {}", clock(schedule.next_at.unwrap_or_default())),
        Paused => "멈춤".into(),
        Ended => "종료".into(),
    };
    let max = schedule
        .max_runs
        .map_or_else(|| "-".into(), |limit| limit.to_string());
    let why = schedule
        .last_error
        .as_ref()
        .map(|error| format!(" · {error}"))
        .unwrap_or_default();
    format!("{state} · {}/{max}{why}", schedule.runs)
}

fn when(written: &str, heartbeat: bool) -> Option<(Cadence, u64)> {
    let at = now();
    if heartbeat {
        for (suffix, unit) in [('m', 60000), ('h', 3600000)] {
            if let Some(amount) = written
                .strip_suffix(suffix)
                .and_then(|amount| amount.parse::<u64>().ok())
            {
                let ms = amount.checked_mul(unit)?;
                return (60000..=MAX_INTERVAL)
                    .contains(&ms)
                    .then_some((Cadence::Every(ms), at.saturating_add(ms)));
            }
        }
    }
    let cadence = Cadence::parse(written)?;
    let next = Cron::parse(written)
        .ok()?
        .next_local((at / 1000) as i64)
        .ok()??;
    Some((cadence, next as u64 * 1000))
}

fn expiry(written: &str) -> Option<u64> {
    let (date, time) = written.split_once(' ')?;
    let date = Date::parse(date).ok()?;
    let (hour, minute) = time.split_once(':')?;
    if hour.len() != 2
        || minute.len() != 2
        || !hour
            .bytes()
            .chain(minute.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let expr = format!("{} {} {} {} *", minute, hour, date.day, date.month);
    let at = now();
    let seconds = Cron::parse(&expr)
        .ok()?
        .next_local((date.to_days() - 2) * 86400)
        .ok()??;
    let ms = seconds as u64 * 1000;
    (DateTime::local(seconds, 0).ok()?.date == date && ms > at && ms <= at + MAX_LIFETIME)
        .then_some(ms)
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
    pub(super) fn search(&self, written: &str, rows: &mut Vec<Row>) {
        let Self::Create(plan) = self else { return };
        let heartbeat = matches!(plan.target, Target::Agent { .. });
        let typed = match plan.step {
            Step::When => match when(written, heartbeat) {
                Some((_, at)) => row(NEW, format!("다음 {}", clock(at)), true),
                None => row(NEW, "주기를 확인하세요", false),
            },
            Step::Text | Step::Name if mask_text(written) != written => row(NEW, KEYLIKE, false),
            Step::Text => row(NEW, "다음", clean_instruction(written).is_some()),
            Step::Count | Step::Expiry if written.is_empty() => return,
            Step::Count => row(
                NEW,
                "최대 횟수 (1~10,000회)",
                written
                    .parse::<u32>()
                    .is_ok_and(|count| (1..=MAX_RUNS).contains(&count)),
            ),
            Step::Expiry => row(
                NEW,
                "만료 시각 (YYYY-MM-DD HH:MM)",
                expiry(written).is_some(),
            ),
            Step::Name => row(
                NEW,
                "일정 만들기",
                written.is_empty() || clean_name(written).is_some(),
            ),
        };
        *rows = vec![typed];
    }
}

impl Shell {
    pub(super) fn start_schedule(&mut self, heartbeat: bool, measure: &dyn Measure) -> Result<()> {
        let mut text = String::new();
        let target = if heartbeat {
            let Some(agent) = self.chosen_agent() else {
                return Ok(());
            };
            if agent.setup.is_plain() || agent.setup.cap.is_none() {
                self.warn("토큰 상한을 먼저 정하세요");
                return Ok(());
            }
            text = "이어서 해 줘".into();
            Target::Agent { agent: agent.id }
        } else {
            let fresh = self.talk().filter(|talk| talk.agent.is_none());
            let Some(space) = fresh
                .map(|talk| talk.space)
                .or_else(|| self.here().map(|space| space.id))
            else {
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
            if let Some(talk) = fresh {
                text = talk.composer.text().trim().into();
            }
            if fresh.is_none() || !self.projects.manner_chosen {
                setup.manner = Manner::Reads;
            }
            setup.cap.get_or_insert(5_000_000);
            Target::Space { space, setup }
        };
        self.plan(Box::new(Plan::new(target, text)), measure)
    }

    pub(super) fn schedule_setup(
        &mut self,
        space: Key,
        setup: Setup,
        text: String,
        measure: &dyn Measure,
    ) -> Result<()> {
        let target = Target::Space { space, setup };
        self.plan(Box::new(Plan::new(target, text)), measure)
    }

    fn plan(&mut self, plan: Box<Plan>, measure: &dyn Measure) -> Result<()> {
        let heartbeat = matches!(plan.target, Target::Agent { .. });
        let (hint, options): (_, &[&str]) = match plan.step {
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
        if matches!(plan.step, Step::Text) && !plan.text.is_empty() {
            let line = plan.text.replace(['\n', '\t', '\r'], " ");
            let mut state = EditState::new(&line)?;
            state.apply(Edit::SelectAll)?;
            palette.field = Field::new(Area::Field.id(), state).with_hint(hint)?;
        }
        self.ask(Purpose::Schedule(Prompt::Create(plan)), palette, measure)
    }

    pub(super) fn manage(&mut self, measure: &dyn Measure) -> Result<()> {
        let all = &self.projects.schedules;
        if all.is_empty() {
            self.warn("일정과 하트비트가 없습니다");
            return Ok(());
        }
        let keys = all.iter().map(|schedule| schedule.id).collect();
        let rows = all
            .iter()
            .zip(FIRST..)
            .map(|(schedule, id)| {
                let kind = match schedule.target {
                    Target::Agent { .. } => "하트비트",
                    Target::Space { .. } => "일정",
                };
                Row {
                    detail: detail(schedule),
                    ..row(Id(id), format!("{kind} {}", schedule.name), true)
                }
            })
            .collect();
        self.ask(
            Purpose::Schedule(Prompt::List(keys)),
            Palette::new(rows, "일정과 하트비트")?,
            measure,
        )
    }

    pub(super) fn schedule_actions(&mut self, key: Key, measure: &dyn Measure) -> Result<()> {
        let Some(schedule) = self
            .projects
            .schedules
            .iter()
            .find(|schedule| schedule.id == key)
        else {
            return Ok(());
        };
        let resume = schedule.state == Paused;
        let mut rows = Vec::new();
        if schedule.state != Ended {
            rows.push(row(
                Id(FIRST),
                if resume { "다시 켜기" } else { "멈추기" },
                true,
            ));
        }
        rows.push(row(NEW, "지우기", true));
        let palette = Palette::new(rows, &schedule.name)?;
        self.ask(
            Purpose::Schedule(Prompt::Actions(key, resume)),
            palette,
            measure,
        )
    }

    pub(super) fn schedule_step(
        &mut self,
        prompt: Prompt,
        chosen: Id,
        written: &str,
        measure: &dyn Measure,
    ) -> Result<()> {
        let index = chosen.0.checked_sub(FIRST).map(|index| index as usize);
        let call = match prompt {
            Prompt::List(keys) => {
                return match index.and_then(|index| keys.get(index)) {
                    Some(key) => self.schedule_actions(*key, measure),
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
                    measure,
                );
            }
            Prompt::Actions(id, active) => Call::ScheduleSet { id, active },
            Prompt::Delete(id) if chosen == NEW => Call::ScheduleDelete { id },
            Prompt::Delete(_) => return Ok(()),
            Prompt::Create(mut plan) => {
                let heartbeat = matches!(plan.target, Target::Agent { .. });
                match plan.step {
                    Step::When => {
                        plan.cadence = when(written, heartbeat).map(|parsed| parsed.0);
                        plan.step = if plan.organizes() {
                            Step::Count
                        } else {
                            Step::Text
                        };
                        return self.plan(plan, measure);
                    }
                    Step::Text => {
                        if plan.text.replace(['\n', '\t', '\r'], " ") != written {
                            plan.text = written.into();
                        }
                        plan.step = Step::Count;
                        return self.plan(plan, measure);
                    }
                    Step::Count => {
                        plan.max_runs = match index {
                            None => written.parse().ok(),
                            Some(index) => [0, 1, 5, 20, 100]
                                .get(index)
                                .copied()
                                .filter(|count| *count != 0),
                        };
                        plan.step = Step::Expiry;
                        return self.plan(plan, measure);
                    }
                    Step::Expiry => {
                        plan.expires_at = match index {
                            None => expiry(written),
                            Some(index) => [0u64, 1, 7, 30]
                                .get(index)
                                .filter(|count| **count > 0)
                                .map(|days| now() + days * 86400000),
                        };
                        if index.is_none() && plan.expires_at.is_none() {
                            self.warn("만료 시각을 확인하세요");
                            return Ok(());
                        }
                        if !heartbeat {
                            plan.step = Step::Name;
                            return self.plan(plan, measure);
                        }
                    }
                    Step::Name => {}
                }

                let Some(cadence) = plan.cadence else {
                    return Ok(());
                };
                Call::ScheduleAdd {
                    name: (!heartbeat && !written.is_empty()).then(|| written.into()),
                    target: plan.target,
                    text: plan.text,
                    cadence,
                    max_runs: plan.max_runs,
                    expires_at: plan.expires_at,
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
        if let Some(error) = error {
            return self.warn(match error {
                Refusal::Full => "일정과 하트비트는 50개까지 만들 수 있습니다",
                Refusal::Exists => "이미 켜 둔 하트비트가 있습니다",
                Refusal::Unsaved => "일정을 저장하지 못했습니다",
                Refusal::Invalid => "주기와 만료 시각, 대상 상태를 확인하세요",
                _ => crate::reason::reason(error),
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
