use super::notes::{Folder, example, look_around, rewrite, vault};
use super::*;
use crate::shell::commands::{READ_OR_EDIT, SHOW_TASKS};
use kestrel_base::{
    rng::Rng,
    speed::{best, is_within},
};
use kestrel_macos::{CoreMeasure, Renderer};
use kestrel_sys::apple::Bitmap;
use kestrel_ui::{
    Builder, DisplayList, Flow, FlowLink, FlowNode, Id, Motion, ScrollPhase, ScrollUnit, WheelEvent,
};
use std::time::{Duration, Instant};

const WINDOW: (u32, u32) = (1440, 900);
const FRAME: Duration = Duration::from_millis(8);
const REPLY: Duration = Duration::from_millis(16);

struct Screen {
    renderer: Renderer,
    bitmap: Bitmap,
    shown: DisplayList,
}

impl Screen {
    fn new(list: DisplayList) -> Self {
        let mut screen = Self {
            renderer: Renderer::new().unwrap(),
            bitmap: Bitmap::new(WINDOW.0, WINDOW.1, 2).unwrap(),
            shown: list.clone(),
        };
        screen.paint(&list, list.size().rect());
        screen
    }

    fn paint(&mut self, list: &DisplayList, area: Rect) {
        let mut canvas = self.bitmap.canvas();
        self.renderer.draw(&mut canvas, list, 2.0, area).unwrap();
    }

    fn show(&mut self, list: DisplayList) {
        let areas = list.changes(&self.shown);
        assert_ne!(areas.list(), []);
        for area in areas.list() {
            self.paint(&list, *area);
        }
        self.shown = list;
    }
}

fn window() -> Size {
    size(f64::from(WINDOW.0), f64::from(WINDOW.1))
}

fn long_note() -> String {
    let line = |at: usize| match at % 10 {
        0 => format!("## {at}번째 제목\n"),
        1 | 8 => "\n".to_owned(),
        2 | 3 => format!("- [[노트 {at}]]에서 `코드 {at}`을 옮겨 적은 항목\n"),
        _ => {
            format!("{at}번째 줄에는 창 너비를 넘겨 접히도록 합성 문장을 길게 적는다. ").repeat(3)
                + "\n"
        }
    };
    (0..10_000).map(line).collect()
}

fn wheel(at: Point, dy: f64) -> Event {
    let (phase, momentum) = (ScrollPhase::Changed, ScrollPhase::None);
    let turn = WheelEvent::new(at, 0.0, dy, ScrollUnit::Points, phase, momentum);
    Event::Wheel(turn.unwrap())
}

#[test]
#[ignore = "speed"]
fn speed_a_note_of_ten_thousand_lines_answers_at_once() {
    let measure = CoreMeasure::new().unwrap();
    let mut shell = example(&measure);
    rewrite(&mut shell, &long_note(), &measure);
    let to_start = Edit::Move {
        to: Motion::TextStart,
        shift: false,
    };
    shell.event(Event::Edit(to_start), &measure).unwrap();
    let mut screen = Screen::new(shell.frame(window(), false, &measure).unwrap());
    let middle_of_note = Point::new(700.0, 450.0).unwrap();
    let typing = best(60, || {
        let insert = Edit::Insert {
            text: "글".to_owned(),
            replace: None,
        };
        shell.event(Event::Edit(insert), &measure).unwrap();
        screen.show(shell.frame(window(), false, &measure).unwrap());
    });
    assert!(is_within("typing", typing, REPLY));
    for view in ["scrolling the text", "scrolling the page"] {
        let scrolling = best(60, || {
            shell.event(wheel(middle_of_note, -37.0), &measure).unwrap();
            screen.show(shell.frame(window(), false, &measure).unwrap());
        });
        assert!(is_within(view, scrolling, FRAME));
        shell.command(READ_OR_EDIT, &measure).unwrap();
        screen.show(shell.frame(window(), false, &measure).unwrap());
    }
}

#[test]
#[ignore = "speed"]
fn speed_a_flow_of_five_hundred_cards_moves_smoothly() {
    let mut rng = Rng::from_seed(7);
    let nodes: Vec<_> = (0..500)
        .map(|at| FlowNode {
            id: Id(at + 1),
            column: at as usize / 13,
            title: format!("에이전트 {at}"),
            kind: "하위 에이전트".to_owned(),
            state: "실행 중".to_owned(),
            detail: format!("시험 {at}번을 돌리고 결과를 모으는 중"),
            tone: Role::Focus,
        })
        .collect();
    let mut pairs = HashSet::new();
    while pairs.len() < 2_000 {
        let (from, to) = (rng.below(500) + 1, rng.below(500) + 1);
        if from != to {
            pairs.insert((from, to));
        }
    }
    let links: Vec<_> = pairs
        .into_iter()
        .map(|(from, to)| FlowLink {
            from: Id(from),
            to: Id(to),
            kind: "지시".to_owned(),
            count: 3,
            tone: Role::Muted,
            last: 0,
        })
        .collect();
    let mut flow = Flow::new(&nodes, &links, "흐름", "합계").unwrap();
    let (measure, theme) = (CoreMeasure::new().unwrap(), Theme::new(Mode::Light));
    let whole = window().rect();
    let compose = |flow: &Flow| {
        let mut out = Builder::new(window()).unwrap();
        out.push(Command::Fill {
            rect: whole,
            radius: 0.0,
            color: theme.color(Role::Background),
        })
        .unwrap();
        flow.paint(whole, &theme, &measure, &mut out).unwrap();
        out.finish().unwrap()
    };
    let mut screen = Screen::new(compose(&flow));
    let middle_of_canvas = Point::new(700.0, 200.0).unwrap();
    let moving = best(60, || {
        flow.event(&wheel(middle_of_canvas, 1.0), whole, &measure)
            .unwrap();
        screen.show(compose(&flow));
    });
    assert!(is_within("moving 500 cards", moving, FRAME));
}

#[test]
#[ignore = "speed"]
fn speed_the_longest_note_is_saved_between_two_frames() {
    let folder = Folder::new();
    let line = "- 합성 문장을 적은 항목 하나와 [[링크]]와 #태그\n";
    let text = line.repeat((4 << 20) / line.len() - 1);
    folder.write("긴 글.md", &text);
    let mut shell = vault(&folder);
    press_text(&mut shell, Area::Tree, "긴 글");
    look_around(&mut shell);
    command(&mut shell, READ_OR_EDIT);
    let saving = (0..8).map(|_| {
        typed(&mut shell, "a");
        let later = Instant::now() + Duration::from_secs(1);
        let clock = Instant::now();
        shell.on_tick(later).unwrap();
        clock.elapsed()
    });
    assert!(is_within("saving 4 MiB", saving.min().unwrap(), REPLY));
    assert!(folder.read("긴 글.md").contains("aaaaaaaa"));
}

#[test]
#[ignore = "speed"]
fn speed_ten_thousand_notes_are_found_soon() {
    let folder = Folder::new();
    for group in 0..100 {
        std::fs::create_dir(folder.0.join(format!("묶음 {group}"))).unwrap();
        for note in 0..100 {
            let text = format!("# 노트 {note}\n\n[[노트 {group}]]를 본다. #묶음{group}\n")
                + &"합성 문장을 이어 적은 본문이다. ".repeat(20)
                + &format!("\n\n- [ ] 노트 {group}-7을 옮겨 적기\n- [x] 끝낸 일 {note}\n");
            folder.write(&format!("묶음 {group}/노트 {group}-{note}.md"), &text);
        }
    }
    let mut shell = vault(&folder);
    let clock = Instant::now();
    look_around(&mut shell);
    assert!(is_within(
        "indexing",
        clock.elapsed(),
        Duration::from_secs(3)
    ));
    let listing = (0..5).map(|at| {
        folder.write(&format!("바깥 {at}.md"), "# 바깥에서 온 노트\n");
        look_around(&mut shell)
    });
    assert!(is_within("listing a note", listing.min().unwrap(), REPLY));
    assert_eq!(shell.notes.as_ref().unwrap().count(), 10_005);
    command(&mut shell, SHOW_TASKS);
    let sifting = best(20, || typed(&mut shell, "옮"));
    assert!(is_within("sifting 20,000 tasks", sifting, REPLY * 2));
    let notes = shell.notes.as_ref().unwrap();
    let id = notes.find("노트 5-7").unwrap();
    shell.open_note(id, &Fixed).unwrap();
    let clock = Instant::now();
    look_around(&mut shell);
    let mentions = Duration::from_millis(300);
    assert!(is_within("finding mentions", clock.elapsed(), mentions));
    let note = shell.note().unwrap();
    let (places, _) = shell.notes.as_ref().unwrap().mentions(note).unwrap();
    assert_eq!(places.len(), 99);
}
