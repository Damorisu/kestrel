use super::agents::{agent, overview};
use super::notes::{Folder, look_around, section};
use super::projects::{Tied, project};
use super::*;
use crate::note::Notes;
use crate::shell::commands::NEAR_NOTES;
use kestrel_base::rng::Rng;
use kestrel_proto::Agent;
use std::collections::BTreeSet;

fn session(agent: &Agent, project: &str, body: &str) -> String {
    let id = agent.id;
    format!(
        "---\ntype: session\nagent: \"{id}\"\nproject: {project}\nspace: 기본\nbranch: main\n---\n{body}\n"
    )
}

#[test]
fn notes_and_agents_are_shown_beside_each_other() {
    let hawk = project("매", Some("main"));
    let [first, second] = ["표 고치기", "글 고치기"].map(|title| agent(&hawk, title));
    let folder = Folder::with_notes();
    let given = session(&first, "매", "> [[첫 모임#다음]]을 해 줘");
    folder.write("첫 세션.md", &given);
    folder.write("둘째 세션.md", &session(&second, "매", "글"));
    folder.write(
        "결정.md",
        &format!("---\nagent: \"{}\"\n---\n결정", first.id),
    );
    folder.write("돌아보기.md", "[[첫 세션]]과 [[둘째 세션]]을 읽었다");
    folder.write("다른 일.md", &session(&second, "수리", "글"));
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    assert!(!tied.can(NEAR_NOTES));
    tied.shell.open_vault(&folder.0).unwrap();
    tied.happen([overview(&hawk, &[first.clone(), second])]);
    look_around(&mut tied.shell);
    let beside = |tied: &mut Tied, note: &str| {
        press_text(&mut tied.shell, Area::Tree, note);
        look_around(&mut tied.shell);
        let shown = tied.sees(Area::Records);
        let crew = shown.contains("|에이전트|");
        crew.then(|| section(&tied.shell, "에이전트"))
    };
    press_text(&mut tied.shell, Area::Tree, "회의");
    let one = Some("1|일하는 중|표 고치기".to_owned());
    assert_eq!(beside(&mut tied, "첫 모임"), one);
    assert_eq!(beside(&mut tied, "결정"), one);
    let two = "2|일하는 중|표 고치기|일하는 중|글 고치기";
    assert_eq!(beside(&mut tied, "돌아보기").as_deref(), Some(two));
    assert_eq!(beside(&mut tied, "자료"), None);
    beside(&mut tied, "결정");
    press_text(&mut tied.shell, Area::Records, "표 고치기");
    assert_eq!(tied.shell.talking_to().unwrap().id, first.id);
    show(&tied.shell, 1440.0, 900.0);
    let near = "4|노트|결정|첫 세션|회의|첫 모임|돌아보기";
    assert_eq!(tied.sees(Area::Records), near);
    press_text(&mut tied.shell, Area::Records, "돌아보기");
    assert_eq!(tied.shell.note().unwrap().title, "돌아보기");
    press_text(&mut tied.shell, Area::Tree, "매");
    let summary = tied.sees(Area::Summary);
    assert!(summary.contains("노트 둘째 세션|노트 첫 세션"), "{summary}");
    assert!(!summary.contains("다른 일"));
    command(&mut tied.shell, NEAR_NOTES);
    assert_eq!(tied.sees(Area::Results), "둘째 세션|첫 세션");
    assert_eq!(tied.sees(Area::Field), "매 · 노트 2개");
}

#[test]
fn every_note_an_agent_is_beside_shows_that_agent() {
    let mut rng = Rng::from_seed(77);
    for _ in 0..30 {
        let folder = Folder::new();
        let crew = ["가", "나", "다"];
        let names: Vec<String> = (0..12).map(|n| format!("글{n}")).collect();
        let mut owners = Vec::new();
        let mut links = BTreeSet::new();
        for (at, name) in names.iter().enumerate() {
            let owner = rng.pick(&["", "", "가", "나", "다"]).copied().unwrap();
            let mut text = format!("---\nagent: {owner}\n---\n");
            for _ in 0..rng.below(3) {
                let to = rng.below(12) as usize;
                text += &format!("[[글{to}]]\n\n");
                links.insert((at, to));
            }
            folder.write(&format!("{name}.md"), &text);
            owners.push(owner);
        }
        let mut notes = Notes::folder(&folder.0).unwrap();
        while !notes.indexed {
            notes.watch(Instant::now(), true).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        for owner in crew {
            let near = |at: usize| {
                let own = |at: usize| owners[at] == owner;
                let joined = |&(from, to): &(usize, usize)| {
                    from != to && (from == at && own(to) || to == at && own(from))
                };
                own(at) || links.iter().any(joined)
            };
            let expected: BTreeSet<String> = (0..names.len())
                .filter(|at| near(*at))
                .map(|at| names[at].clone())
                .collect();
            let found = notes.of_agent(owner).into_iter().map(|row| row.title);
            assert_eq!(found.collect::<BTreeSet<_>>(), expected);
            for name in &names {
                let crew = notes.agents_of(&format!("{name}.md"));
                assert_eq!(crew.contains(owner), expected.contains(name), "{name}");
            }
        }
    }
}
