use super::agents::{agent, overview, told};
use super::gather::shelf;
use super::notes::{Folder, look_around};
use super::profiles::write;
use super::projects::{Tied, project};
use super::terminals::double_click;
use super::*;
use crate::link::Happening;
use crate::shell::commands::{CLOSE_TAB, GATHER_IN, SHOW_FLOW};
use crate::shell::flow::{Kind, Part};
use kestrel_base::id::Id as Key;
use kestrel_proto::{Agent, Call, Organized, Pull, Refusal, Reply};
use std::slice::from_ref;

const START: u64 = 1_700_000_000_000;

fn saved(folder: &Folder, by: &Agent, path: &str, at: u64) -> Organized {
    Organized {
        id: Key::new().unwrap(),
        vault: folder.0.to_str().unwrap().to_owned(),
        path: path.to_owned(),
        form: "decision".to_owned(),
        agent: by.id,
        sources: Vec::new(),
        created: START + at * 60_000,
        kept: None,
    }
}

fn answer(folder: &Folder, reply: Reply) -> Happening {
    let vault = folder.0.to_str().unwrap().to_owned();
    Happening::Answer(Call::Organized { vault }, Ok(reply))
}

#[test]
fn what_an_agent_made_stands_at_the_end_of_the_flow() {
    let folder = Folder::with_notes();
    std::fs::create_dir(folder.0.join("정리")).unwrap();
    folder.write("정리/무엇을 쓸까.md", "# 무엇을 쓸까\n\n본문\n");
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    tied.shell.open_vault(&folder.0).unwrap();
    look_around(&mut tied.shell);
    let mut worker = agent(&hawk, "고치기");
    worker.pulls = vec![Pull {
        at: START + 120_000,
        repository: "o/r".to_owned(),
        number: 12,
    }];
    let other = agent(&hawk, "남의 일");
    let first = saved(&folder, &worker, "정리/무엇을 쓸까.md", 1);
    let gone = saved(&folder, &worker, "정리/없앤 것.md", 3);
    let mut stranger = saved(&folder, &worker, "정리/딴것.md", 2);
    stranger.agent = Key::new().unwrap();
    let all = [first.clone(), gone, stranger];
    tied.happen([
        overview(&hawk, &[worker.clone(), other]),
        answer(&folder, shelf("정리", &all)),
    ]);
    command(&mut tied.shell, SHOW_FLOW);
    let log = tied.shell.projects.log().unwrap();
    let parts = log.parts.iter().map(|part| {
        let Part {
            column,
            title,
            kind,
            state,
            ..
        } = part;
        (*column, title.as_str(), kind.as_str(), state.as_str())
    });
    let parts: Vec<_> = parts.collect();
    assert_eq!(
        parts[3..],
        [
            (2, "무엇을 쓸까", "결과 · 노트", "초안"),
            (2, "PR #12", "결과 · PR", "제출함"),
            (2, "없앤 것", "결과 · 노트", "초안"),
        ]
    );
    let records = log
        .records
        .iter()
        .map(|one| (one.kind == Kind::Submit, &*one.text));
    let records: Vec<_> = records.collect();
    assert_eq!(
        records,
        [(false, "결정 기록"), (true, "o/r"), (false, "결정 기록")]
    );
    let page = tied.sees(Area::Page);
    assert!(page.contains("제출함|PR #12|결과 · PR"), "{page}");
    double_click(&mut tied, Area::Page, "PR #12");
    assert_eq!(tied.sees(Area::Tabs), "흐름|고치기");
    command(&mut tied.shell, SHOW_FLOW);
    double_click(&mut tied, Area::Page, "없앤 것");
    assert!(
        told(&tied)
            .1
            .contains("옮기거나 지운 노트입니다: 정리/없앤 것")
    );
    double_click(&mut tied, Area::Page, "무엇을 쓸까");
    assert!(tied.sees(Area::Tabs).ends_with("무엇을 쓸까"));
    command(&mut tied.shell, CLOSE_TAB);
    command(&mut tied.shell, SHOW_FLOW);
    super::access::pressed(&mut tied.shell, Area::Page, "무엇을 쓸까");
    assert!(tied.sees(Area::Tabs).ends_with("무엇을 쓸까"));
}

#[test]
fn only_the_latest_results_are_drawn() {
    let folder = Folder::with_notes();
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    tied.shell.open_vault(&folder.0).unwrap();
    look_around(&mut tied.shell);
    let worker = agent(&hawk, "고치기");
    let made = (0..20).map(|n| saved(&folder, &worker, &format!("정리/{n}.md"), n));
    let made: Vec<_> = made.collect();
    tied.happen([
        overview(&hawk, from_ref(&worker)),
        answer(&folder, shelf("정리", &made)),
    ]);
    let parts = tied.shell.projects.log().unwrap().parts;
    let titles: Vec<_> = parts[2..].iter().map(|part| part.title.as_str()).collect();
    assert_eq!(titles.len(), 12);
    assert_eq!((titles[0], titles[11]), ("8", "19"));
}

#[test]
fn organized_notes_are_gathered_where_a_person_says() {
    let folder = Folder::with_notes();
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    assert!(!tied.can(GATHER_IN));
    tied.shell.open_vault(&folder.0).unwrap();
    look_around(&mut tied.shell);
    assert!(!tied.can(GATHER_IN));
    tied.happen([answer(&folder, shelf("정리", &[]))]);
    assert!(tied.can(GATHER_IN));
    tied.asks();
    let vault = folder.0.to_str().unwrap().to_owned();
    let call = |folder: &str| Call::Shelf {
        vault: vault.clone(),
        folder: folder.to_owned(),
    };
    for (written, by_hand, asked) in [
        ("회의", false, vec![]),
        ("회의", true, vec![call("회의")]),
        ("새 곳/안", true, vec![call("새 곳/안")]),
        ("쌍점:", true, vec![]),
        ("정리", true, vec![]),
    ] {
        command(&mut tied.shell, GATHER_IN);
        write(&mut tied, written, by_hand);
        assert_eq!(tied.asks(), asked, "{written} {by_hand}");
        tied.shell.show_palette(false, &Fixed).unwrap();
    }
    tied.happen([Happening::Answer(call("회의"), Ok(Reply::Done))]);
    assert!(told(&tied).1.contains("이제 정리 노트를 모읍니다: 회의"));
    tied.happen([Happening::Answer(call("회의"), Err(Refusal::Invalid))]);
    assert!(told(&tied).1.contains("모을 수 없는 폴더"));
}
