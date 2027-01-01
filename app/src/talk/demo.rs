use kestrel_base::Result;
use kestrel_base::id::Id;
use kestrel_proto::{
    Act, Agent, Ask, Condition, Deed, Moment, Overview, Past, Project, Provider, Setup, Space,
    Timeline,
};

const START: u64 = 1_700_000_000_000;
const TITLE: &str = "표의 빈 칸이 사라지는 문제 고치기";
const TASK: &str =
    "표의 빈 칸이 사라지는 문제를 고쳐 줘. 시험도 하나 추가하고, 끝나면 브랜치를 올려 줘.";
const PATCH: &str = "-    row.split('|').filter(|cell| !cell.is_empty())\n+    let row = row.trim().trim_matches('|');\n+    row.split('|').map(str::trim)";
const FAILED: &str = "running 12 tests\ntest table::keeps_empty_cells ... FAILED\n\n  left: [\"매\", \"솔개\"]\n right: [\"매\", \"\", \"솔개\"]\n\ntest result: FAILED. 11 passed; 1 failed";
const REPORT: &str = "빈 칸이 사라지던 까닭을 찾아 고쳤습니다.\n\n- `split_cells`가 **빈 칸을 걸러** 내고 있었습니다.\n- 양 끝의 `|`만 떼고 나누도록 바꿨습니다.\n- 빈 칸이 있는 표를 확인하는 시험을 추가했고, 시험 12개가 통과합니다.\n\n이제 브랜치를 올리겠습니다.";
const PUSH: &str = "git push origin fix/table-cells";

fn called(call: &str, deed: Deed, what: &str) -> Act {
    Act::Called {
        call: call.to_owned(),
        deed,
        what: what.to_owned(),
    }
}

fn returned(call: &str, text: &str, failed: bool) -> Act {
    Act::Returned {
        call: call.to_owned(),
        text: text.to_owned(),
        failed,
    }
}

pub(crate) fn demo() -> Result<(Overview, Timeline)> {
    let (project, space) = (Id::new()?, Id::new()?);
    let ask = Ask {
        id: 1,
        at: START,
        deed: Deed::Run,
        what: PUSH.to_owned(),
        detail: String::new(),
        cut: false,
    };
    let acts = [
        Act::Told(TASK.to_owned()),
        Act::Said("표를 칸으로 나누는 코드를 먼저 살펴보겠습니다.".to_owned()),
        called("a", Deed::Search, "split_cells"),
        returned("a", "src/table.rs:41\nsrc/table.rs:88", false),
        called("b", Deed::Read, "src/table.rs"),
        returned("b", "164줄", false),
        called("c", Deed::Run, "cargo test table"),
        returned("c", FAILED, true),
        called("d", Deed::Write, "src/table.rs"),
        Act::Changed {
            call: "d".to_owned(),
            path: "src/table.rs".to_owned(),
            added: 2,
            removed: 1,
            patch: PATCH.to_owned(),
        },
        called("e", Deed::Run, "cargo test table"),
        returned("e", "test result: ok. 12 passed; 0 failed", false),
        Act::Said(REPORT.to_owned()),
        Act::Asked(ask.clone()),
    ];
    let agent = Agent {
        id: Id::new()?,
        space,
        setup: Setup {
            cap: Some(1_000_000),
            ..Setup::usual(Provider::Claude)
        },
        title: TITLE.to_owned(),
        labels: vec!["시험".to_owned()],
        condition: Condition::Working,
        opened: START,
        changed: START,
        model: Some("claude-sonnet-5".to_owned()),
        tokens: 48_210,
        asks: vec![ask],
        trail: Vec::new(),
        past: Past::default(),
        archived: false,
        away: false,
        note: None,
        pulls: Vec::new(),
        kin: None,
    };
    let project = Project {
        id: project,
        name: "솔개".to_owned(),
        spaces: vec![Space {
            id: space,
            name: "연습 공간".to_owned(),
            path: "/솔개".to_owned(),
            branch: Some("fix/table-cells".to_owned()),
            missing: false,
            archived: false,
        }],
    };
    let overview = Overview {
        projects: vec![project],
        agents: vec![agent],
        ..Overview::default()
    };
    let moments = acts.map(|act| Moment { at: START, act });
    let moments = moments.to_vec();
    Ok((overview, Timeline { first: 0, moments }))
}
