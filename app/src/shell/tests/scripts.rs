use super::profiles::enter;
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::shell::commands::{ARCHIVE_SPACE, SCRIPTS};
use kestrel_base::id::Id as Key;
use kestrel_proto::{
    Call, Overview, Part, Project, Refusal, Reply, Restart, Script, Scripts, Service, Source,
    Space, Terminal, Watch,
};

fn script(part: Part, name: &str, command: &[&str], watch: Watch) -> Script {
    Script {
        part,
        name: name.into(),
        program: format!("/a/{}", command[0]),
        command: command.iter().map(|word| (*word).to_owned()).collect(),
        watch,
    }
}

fn scripts(space: Key, trusted: bool) -> Scripts {
    let watch = Watch {
        variable: Some("PORT".into()),
        port: None,
        health: Some("/health".into()),
        restart: Restart::OnFailure,
    };
    Scripts {
        space,
        digest: "ab".repeat(32),
        trusted,
        all: vec![
            script(Part::Setup, "준비", &["setup", "a b"], Watch::nothing()),
            script(Part::Archive, "정리", &["clean"], Watch::nothing()),
            script(Part::Server, "웹", &["npm", "run"], watch),
        ],
    }
}

fn asked(tied: &Tied) -> Vec<Call> {
    let asked = tied.asks().into_iter();
    let asked = asked.filter(|call| {
        matches!(
            call,
            Call::Scripts { .. }
                | Call::Trust { .. }
                | Call::Launch { .. }
                | Call::End { .. }
                | Call::Archive { .. }
        )
    });
    asked.collect()
}

fn launch(scripts: &Scripts, name: &str) -> Call {
    Call::Launch {
        space: scripts.space,
        name: name.into(),
        digest: scripts.digest.clone(),
    }
}

fn hear(tied: &mut Tied, space: Key, scripts: Option<Scripts>) {
    let answer = Ok(Reply::Scripts(scripts));
    tied.happen([Happening::Answer(Call::Scripts { space }, answer)]);
}

fn seen(tied: &mut Tied, project: &Project, terminals: &[Terminal]) {
    tied.happen([Happening::Overview(Overview {
        projects: vec![project.clone()],
        terminals: terminals.to_vec(),
        ..Overview::default()
    })]);
}

#[test]
fn what_will_run_is_read_before_it_is_trusted() {
    let hawk = project("매", None);
    let space = hawk.spaces[0].id;
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    press_text(&mut tied.shell, Area::Tree, "매");
    command(&mut tied.shell, SCRIPTS);
    assert_eq!(asked(&tied), [Call::Scripts { space }]);
    hear(&mut tied, space, None);
    assert!(tied.sees(Area::Results).contains("kestrel.json이 없습니다"));
    command(&mut tied.shell, SCRIPTS);
    let new = scripts(space, false);
    hear(&mut tied, space, Some(new.clone()));
    assert!(tied.sees(Area::Results).contains("읽고 신뢰하기"));
    enter(&mut tied, true);
    let card = tied.sees(Area::Ask);
    for part in [
        "스크립트 신뢰",
        "준비 명령",
        "setup \"a b\"",
        "실행 파일: /a/npm",
        "빈 포트를 PORT에 넣음 · /health로 살펴봄",
    ] {
        assert!(card.contains(part), "{part}: {card}");
    }
    assert_eq!(asked(&tied), [Call::Scripts { space }]);
    std::thread::sleep(std::time::Duration::from_millis(550));
    for by_hand in [false, true] {
        for kind in [PointerKind::Down, PointerKind::Up] {
            super::agents::touch(&mut tied, Area::Allow, kind, by_hand);
        }
        let trust = Call::Trust {
            space,
            digest: new.digest.clone(),
        };
        let wanted = if by_hand { vec![trust] } else { Vec::new() };
        assert_eq!(asked(&tied), wanted);
    }
    assert!(tied.shell.card.is_none());
    let known = scripts(space, true);
    let running = Terminal {
        service: Some(Service {
            part: Part::Server,
            name: "웹".into(),
            port: Some(5_173),
            healthy: Some(false),
            restarts: 2,
        }),
        ..super::terminals::terminal(&hawk, 1, None)
    };
    for (live, wanted) in [
        (&[][..], launch(&known, "웹")),
        (std::slice::from_ref(&running), Call::End { id: running.id }),
    ] {
        seen(&mut tied, &hawk, live);
        command(&mut tied.shell, SCRIPTS);
        hear(&mut tied, space, Some(known.clone()));
        typed(&mut tied.shell, "웹");
        enter(&mut tied, true);
        assert_eq!(asked(&tied), [Call::Scripts { space }, wanted]);
    }
    let tree = tied.sees(Area::Tree);
    assert!(tree.contains("응답 없음|웹 :5173 · 다시 2"), "{tree}");
}

#[test]
fn what_a_row_says_is_what_it_does() {
    let hawk = project("매", None);
    let space = hawk.spaces[0].id;
    let known = scripts(space, true);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    press_text(&mut tied.shell, Area::Tree, "매");
    let running = Terminal {
        service: Some(Service {
            part: Part::Server,
            name: "웹".into(),
            port: None,
            healthy: None,
            restarts: 0,
        }),
        ..super::terminals::terminal(&hawk, 1, None)
    };
    let live = std::slice::from_ref(&running);
    for (before, after, row, wanted) in [
        (live, &[][..], "서버 웹 끄기", None),
        (&[][..], live, "서버 웹 켜기", Some(launch(&known, "웹"))),
    ] {
        seen(&mut tied, &hawk, before);
        command(&mut tied.shell, SCRIPTS);
        hear(&mut tied, space, Some(known.clone()));
        typed(&mut tied.shell, "웹");
        assert!(tied.sees(Area::Results).contains(row));
        seen(&mut tied, &hawk, after);
        enter(&mut tied, true);
        let all = [Some(Call::Scripts { space }), wanted.clone()];
        let all: Vec<_> = all.into_iter().flatten().collect();
        assert_eq!(asked(&tied), all);
        if wanted.is_none() {
            assert_eq!(super::agents::told(&tied).1, "이미 끝난 서버입니다");
        }
    }
}

#[test]
fn a_new_workspace_is_prepared_and_an_old_one_cleaned() {
    let mut hawk = project("매", Some("main"));
    let space = Key::new().unwrap();
    hawk.spaces.push(Space {
        id: space,
        name: "둘째".into(),
        ..hawk.spaces[0].clone()
    });
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    let project = hawk.id;
    let made = |source: Source| {
        let call = Call::Make { project, source };
        Happening::Answer(call, Ok(Reply::Added(space)))
    };
    tied.happen([made(Source::Pull(3))]);
    assert_eq!(asked(&tied), []);
    tied.happen([made(Source::New("둘째".into()))]);
    assert_eq!(asked(&tied), [Call::Scripts { space }]);
    let known = scripts(space, true);
    hear(&mut tied, space, Some(known.clone()));
    assert_eq!(asked(&tied), [launch(&known, "준비")]);
    tied.happen([made(Source::New("둘째".into()))]);
    hear(&mut tied, space, Some(scripts(space, false)));
    assert!(tied.sees(Area::Ask).contains("준비 명령"));
    assert_eq!(asked(&tied), [Call::Scripts { space }]);
    let trust = Call::Trust {
        space,
        digest: known.digest.clone(),
    };
    tied.happen([Happening::Answer(trust, Ok(Reply::Done))]);
    assert_eq!(asked(&tied), [launch(&known, "준비")]);

    let away = Call::Archive {
        id: space,
        archived: true,
    };
    for (found, wanted) in [
        (Ok(Some(known.clone())), launch(&known, "정리")),
        (Ok(Some(scripts(space, false))), away.clone()),
        (Ok(None), away.clone()),
        (Err(Refusal::Invalid), away.clone()),
    ] {
        press_text(&mut tied.shell, Area::Tree, "둘째");
        command(&mut tied.shell, ARCHIVE_SPACE);
        let answer = found.map(Reply::Scripts);
        tied.happen([Happening::Answer(Call::Scripts { space }, answer)]);
        assert_eq!(asked(&tied), [Call::Scripts { space }, wanted]);
    }
}
