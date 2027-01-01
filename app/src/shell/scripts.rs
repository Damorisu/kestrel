use super::asks::UNSURE;
use super::places::{FIRST, NEW, Purpose, row};
use super::{Palette, Shell};
use crate::reason::reason;
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Part, Refusal, Restart, Script, Scripts, Source, Stage, Terminal};
use kestrel_ui::{Id, Measure, Result, Role, Row};

const HINT: &str = "kestrel.json의 명령과 서버";
const FINDING: &str = "읽는 중…";
const NONE: &str = "이 작업 공간에 kestrel.json이 없습니다";
const MALFORMED: &str = "kestrel.json의 형식이 맞지 않습니다";
const ABSENT: &str = "kestrel.json에 적힌 프로그램을 찾을 수 없습니다";
const TRUST: &str = "처음 쓰거나 바뀌었습니다";
const GONE: &str = "이미 끝난 서버입니다";
const STOP: u64 = FIRST + 1_000;

#[derive(Default)]
pub(super) struct Bench {
    pub(super) trusting: Option<Scripts>,
    fresh: Option<Key>,
    leaving: Option<Key>,
}

fn quoted(words: &[String]) -> String {
    let plain = |word: &str| {
        let known = |ch: char| ch.is_alphanumeric() || "-_./:=@%+,~".contains(ch);
        !word.is_empty() && word.chars().all(known)
    };
    let words = words.iter().map(|word| match plain(word) {
        true => word.clone(),
        false => format!("{word:?}"),
    });
    words.collect::<Vec<_>>().join(" ")
}

fn rules(script: &Script) -> Option<String> {
    let watch = &script.watch;
    let port = watch.variable.as_ref();
    let port = port.map(|name| format!("빈 포트를 {name}에 넣음"));
    let health = watch.health.as_ref();
    let health = health.map(|path| format!("{path}로 살펴봄"));
    let again = match watch.restart {
        Restart::Never => None,
        Restart::OnFailure => Some("실패하면 다시 띄움".to_owned()),
        Restart::Always => Some("끝나면 다시 띄움".to_owned()),
    };
    let rules: Vec<_> = [port, health, again].into_iter().flatten().collect();
    (!rules.is_empty()).then(|| rules.join(" · "))
}

pub(super) fn listing(scripts: &Scripts) -> String {
    let parts = scripts.all.iter().map(|script| {
        let name = match script.part {
            Part::Setup => "준비 명령 (새 작업 공간을 만들면 실행)".to_owned(),
            Part::Archive => "정리 명령 (보관하기 전에 실행)".to_owned(),
            Part::Server => format!("서버 {}", script.name),
        };
        let lines = [
            Some(name),
            Some(quoted(&script.command)),
            Some(format!("실행 파일: {}", script.program)),
            rules(script),
        ];
        lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
    });
    let parts: Vec<_> = parts.collect();
    let digest = scripts.digest.get(..16).unwrap_or_default();
    format!("{}\n\nSHA-256 {digest}…", parts.join("\n\n"))
}

pub(super) fn service_state(terminal: &Terminal) -> Option<(&'static str, Role)> {
    let service = terminal.service.as_ref()?;
    let runs = terminal.stage() == Stage::Running;
    match service.healthy.filter(|_| runs)? {
        true => Some(("정상", Role::Focus)),
        false => Some(("응답 없음", Role::Warning)),
    }
}

pub(super) fn service_name(terminal: &Terminal) -> Option<String> {
    let service = terminal.service.as_ref()?;
    let port = service.port.map(|port| format!(" :{port}"));
    let again = Some(service.restarts).filter(|count| *count > 0);
    let again = again.map(|count| format!(" · 다시 {count}"));
    Some(format!(
        "{}{}{}",
        service.name,
        port.unwrap_or_default(),
        again.unwrap_or_default()
    ))
}

impl Shell {
    pub(super) fn ask_scripts(&mut self, measure: &dyn Measure) -> Result<()> {
        let Some(space) = self.here().map(|space| space.id) else {
            return Ok(());
        };
        self.projects.ask(Call::Scripts { space });
        let palette = Palette::new(vec![row(NEW, FINDING, false)], HINT)?;
        self.ask(Purpose::Scripts(space, None), palette, measure)
    }

    pub(super) fn made_space(&mut self, space: Key, source: &Source) {
        if let Source::New(_) = source {
            self.bench.fresh = Some(space);
            self.projects.ask(Call::Scripts { space });
        }
    }

    pub(super) fn leave_space(&mut self, space: Key) {
        self.bench.leaving = Some(space);
        self.projects.ask(Call::Scripts { space });
    }

    pub(super) fn hear_scripts(
        &mut self,
        space: Key,
        result: std::result::Result<Option<Scripts>, Refusal>,
    ) -> Result<()> {
        if self.bench.leaving.take_if(|one| *one == space).is_some() {
            let scripts = result.ok().flatten().filter(|one| one.trusted);
            if scripts.is_none_or(|one| !self.launch(&one, Part::Archive)) {
                let archived = true;
                self.projects.ask(Call::Archive {
                    id: space,
                    archived,
                });
            }
            return Ok(());
        }
        if self.bench.fresh == Some(space) {
            let scripts = result.ok().flatten();
            let scripts = scripts.filter(|one| one.all.iter().any(|one| one.part == Part::Setup));
            match scripts {
                Some(one) if one.trusted => {
                    self.bench.fresh = None;
                    self.launch(&one, Part::Setup);
                }
                Some(one) => self.show_trust(one)?,
                None => self.bench.fresh = None,
            }
            return Ok(());
        }
        let waits =
            |one: &&mut Palette| matches!(&one.purpose, Purpose::Scripts(id, None) if *id == space);
        let Some(palette) = self.palette.as_mut().filter(waits) else {
            return Ok(());
        };
        let serving = |name: &str| self.projects.serving(space, name).is_some();
        palette.all = match &result {
            Ok(Some(scripts)) => rows(scripts, serving),
            Ok(None) => vec![row(NEW, NONE, false)],
            Err(Refusal::Invalid) => vec![row(NEW, MALFORMED, false)],
            Err(Refusal::Uninstalled) => vec![row(NEW, ABSENT, false)],
            Err(refusal) => vec![row(NEW, reason(*refusal), false)],
        };
        let scripts = result.ok().flatten();
        palette.purpose = Purpose::Scripts(space, scripts.map(Box::new));
        self.search_palette()
    }

    fn show_trust(&mut self, scripts: Scripts) -> Result<()> {
        self.bench.trusting = Some(scripts);
        self.card = None;
        self.show_ask()?;
        if self.panes.context.width() <= 0.0 {
            self.panes.context.toggle();
        }
        let told = "오른쪽에서 kestrel.json이 실행할 것을 읽고 신뢰할지 정하세요";
        self.notice = Some((Role::Focus, told.to_owned()));
        Ok(())
    }

    fn launch(&mut self, scripts: &Scripts, part: Part) -> bool {
        let name = scripts.all.iter().find(|one| one.part == part);
        let Some(name) = name.map(|one| one.name.clone()) else {
            return false;
        };
        self.projects.ask(Call::Launch {
            space: scripts.space,
            name,
            digest: scripts.digest.clone(),
        });
        true
    }

    pub(super) fn run_script(&mut self, scripts: Scripts, chosen: Id) -> Result<()> {
        if !self.is_pressed() {
            self.warn(UNSURE);
            return Ok(());
        }
        if !scripts.trusted {
            return self.show_trust(scripts);
        }
        let stops = chosen.0 >= STOP;
        let mut all = scripts.all.iter().zip(if stops { STOP } else { FIRST }..);
        let Some((script, _)) = all.find(|(_, id)| Id(*id) == chosen) else {
            return Ok(());
        };
        let space = scripts.space;
        let call = match self.projects.serving(space, &script.name) {
            Some(id) if stops => Call::End { id },
            None if stops => {
                self.warn(GONE);
                return Ok(());
            }
            _ => Call::Launch {
                space,
                name: script.name.clone(),
                digest: scripts.digest.clone(),
            },
        };
        self.projects.ask(call);
        Ok(())
    }

    pub(super) fn trusted(&mut self, space: Key, digest: &str) {
        let told = "신뢰했습니다. 작업 공간 메뉴의 ‘스크립트…’에서 실행하세요";
        self.notice = Some((Role::Focus, told.to_owned()));
        if self.bench.fresh.take_if(|one| *one == space).is_some() {
            self.projects.ask(Call::Launch {
                space,
                name: "준비".to_owned(),
                digest: digest.to_owned(),
            });
        }
    }
}

fn rows(scripts: &Scripts, serving: impl Fn(&str) -> bool) -> Vec<Row> {
    if !scripts.trusted {
        return vec![Row {
            detail: TRUST.to_owned(),
            ..row(NEW, "읽고 신뢰하기…", true)
        }];
    }
    let rows = scripts.all.iter().zip(0..).map(|(script, at)| {
        let (from, title) = match script.part {
            Part::Server if serving(&script.name) => (STOP, format!("서버 {} 끄기", script.name)),
            Part::Server => (FIRST, format!("서버 {} 켜기", script.name)),
            _ => (FIRST, format!("{} 명령 실행", script.name)),
        };
        Row {
            detail: quoted(&script.command),
            ..row(Id(from + at), title, true)
        }
    });
    rows.collect()
}
