use super::*;
use kestrel_ui::{
    Command, Edit, Fixed, Mode, Modifiers, Point, PointerButton, PointerEvent, Rgba, Role, Theme,
};
use std::collections::HashSet;

mod access;
mod agents;
mod attach;
mod cite;
mod crew;
mod daily;
mod find;
mod gather;
mod helpers;
mod journal;
mod ledger;
mod near;
mod notes;
mod organize;
mod places;
mod profiles;
mod projects;
mod recipes;
mod reopen;
mod results;
mod scripts;
mod spaces;
mod speed;
mod talks;
mod terminals;

fn size(w: f64, h: f64) -> Size {
    Size::new(w, h).unwrap()
}

fn opened(w: f64, h: f64) -> Shell {
    let mut shell = Shell::new(true).unwrap();
    show(&shell, w, h);
    send(&mut shell, Event::Focus(true));
    shell
}

fn show(shell: &Shell, w: f64, h: f64) -> String {
    shell.frame(size(w, h), false, &Fixed).unwrap().snapshot()
}

fn send(shell: &mut Shell, event: Event) {
    assert!(shell.event(event, &Fixed).unwrap());
    let size = shell.size.get().unwrap();
    show(shell, size.w(), size.h());
}

fn areas(shell: &mut Shell) -> Regions {
    let size = shell.size.get().unwrap();
    shell.arrange(size, &Fixed).unwrap()
}

fn press(shell: &mut Shell, key: NamedKey, modifiers: Modifiers) {
    for state in [KeyState::Down, KeyState::Up] {
        let key = KeyEvent::new(Key::Named(key), state, false, modifiers).unwrap();
        send(shell, Event::Key(key));
    }
}

fn point(shell: &mut Shell, kind: PointerKind, x: f64, y: f64) {
    point_again(shell, kind, (x, y), 1);
}

fn point_again(shell: &mut Shell, kind: PointerKind, (x, y): (f64, f64), clicks: u32) {
    let at = Point::new(x, y).unwrap();
    let event = PointerEvent::new(kind, at, Some(PointerButton::Left), clicks);
    send(shell, Event::Pointer(event.unwrap()));
}

fn click(shell: &mut Shell, area: Area, y: f64) {
    let rect = areas(shell).get(area);
    let (x, y) = (rect.x() + rect.w() / 2.0, rect.y() + y);
    point(shell, PointerKind::Down, x, y);
    point(shell, PointerKind::Up, x, y);
}

fn press_text(shell: &mut Shell, area: Area, text: &str) {
    let at = spot(shell, area, text);
    point(shell, PointerKind::Down, at.x() + 1.0, at.y());
    point(shell, PointerKind::Up, at.x() + 1.0, at.y());
}

fn typed(shell: &mut Shell, text: &str) {
    let edit = Edit::Insert {
        text: text.to_owned(),
        replace: None,
    };
    send(shell, Event::Edit(edit));
}

fn widths(shell: &mut Shell) -> [f64; 2] {
    let regions = areas(shell);
    [Area::Sidebar, Area::Context].map(|area| regions.get(area).w())
}

fn command(shell: &mut Shell, id: u16) {
    shell.command(id, &Fixed).unwrap();
}

#[test]
fn panes_fill_every_window_and_keep_the_body_readable() {
    let cases = [
        (200.0, 200.0, [0.0, 0.0]),
        (543.0, 400.0, [0.0, 0.0]),
        (544.0, 400.0, [180.0, 0.0]),
        (747.0, 400.0, [240.0, 0.0]),
        (748.0, 400.0, [180.0, 200.0]),
        (960.0, 600.0, [240.0, 280.0]),
        (2560.0, 1440.0, [240.0, 280.0]),
    ];
    for (w, h, expected) in cases {
        let mut shell = opened(w, h);
        assert_eq!(widths(&mut shell), expected, "{w}");
        let regions = areas(&mut shell);
        let row = [
            Area::Sidebar,
            Area::SidebarBar,
            Area::Body,
            Area::ContextBar,
            Area::Context,
        ];
        assert_eq!(row.map(|area| regions.get(area).w()).iter().sum::<f64>(), w);
        assert!(regions.get(Area::Body).w() >= 360.0_f64.min(w), "{w}");
        let column = [Area::Toolbar, Area::Middle, Area::Status];
        assert_eq!(column.map(|a| regions.get(a).h()).iter().sum::<f64>(), h);
    }
}

#[test]
fn every_way_of_folding_the_sidebar_ends_the_same() {
    let ways: [fn(&mut Shell); 3] = [
        |shell| command(shell, TOGGLE_SIDEBAR),
        |shell| click(shell, Area::SidebarButton, 14.0),
        |shell| {
            shell.move_focus(Area::SidebarBar, &Fixed).unwrap();
            press(shell, NamedKey::Enter, Modifiers::NONE);
        },
    ];
    for fold in ways {
        let mut shell = opened(960.0, 600.0);
        assert_eq!(shell.focus, Area::Tree);
        fold(&mut shell);
        assert_eq!(widths(&mut shell), [0.0, 280.0]);
        assert_ne!(shell.focus, Area::Tree);
        fold(&mut shell);
        assert_eq!(widths(&mut shell), [240.0, 280.0]);
    }
}

#[test]
fn resizing_one_side_never_moves_the_other() {
    let mut shell = opened(960.0, 600.0);
    let y = 300.0;
    point(&mut shell, PointerKind::Down, 242.0, y);
    point(&mut shell, PointerKind::Drag, 262.0, y);
    assert_eq!(widths(&mut shell), [260.0, 280.0]);
    point(&mut shell, PointerKind::Drag, 900.0, y);
    assert_eq!(widths(&mut shell), [312.0, 280.0]);
    point(&mut shell, PointerKind::Drag, 0.0, y);
    point(&mut shell, PointerKind::Up, 0.0, y);
    assert_eq!(widths(&mut shell), [180.0, 280.0]);
    press(&mut shell, NamedKey::Right, Modifiers::NONE);
    assert_eq!(widths(&mut shell), [188.0, 280.0]);
    shell.move_focus(Area::ContextBar, &Fixed).unwrap();
    press(&mut shell, NamedKey::Left, Modifiers::NONE);
    assert_eq!(widths(&mut shell), [188.0, 288.0]);
}

#[test]
fn panes_return_to_their_widths_when_the_window_grows_back() {
    let mut shell = opened(1440.0, 900.0);
    point(&mut shell, PointerKind::Down, 242.0, 300.0);
    point(&mut shell, PointerKind::Drag, 322.0, 300.0);
    point(&mut shell, PointerKind::Up, 322.0, 300.0);
    for (w, expected) in [
        (960.0, [320.0, 272.0]),
        (500.0, [0.0, 0.0]),
        (1440.0, [320.0, 280.0]),
    ] {
        show(&shell, w, 600.0);
        assert_eq!(widths(&mut shell), expected, "{w}");
    }
    show(&shell, 500.0, 600.0);
    areas(&mut shell);
    assert_eq!(shell.focus, Area::Tabs);
}

#[test]
fn tab_visits_each_visible_control_in_order() {
    let mut shell = opened(960.0, 600.0);
    let regions = areas(&mut shell);
    let mut order = FOCUS_ORDER.to_vec();
    order.retain(|area| regions.shows(*area));
    assert_eq!(order.len(), FOCUS_ORDER.len() - 16);
    let start = order.iter().position(|a| *a == Area::Tree).unwrap() + 1;
    order.rotate_left(start);
    for expected in order {
        press(&mut shell, NamedKey::Tab, Modifiers::NONE);
        assert_eq!(shell.focus, expected);
    }
    command(&mut shell, TOGGLE_SIDEBAR);
    assert_eq!(shell.focus, Area::Tabs);
    press(&mut shell, NamedKey::Tab, Modifiers::SHIFT);
    press(&mut shell, NamedKey::Tab, Modifiers::SHIFT);
    assert_eq!(shell.focus, Area::ContextButton);
}

#[test]
fn initials_find_one_command_and_enter_runs_it_once() {
    for (query, expected) in [("ㅅㅇㄷ", [0.0, 280.0]), ("ㅁㄹ", [240.0, 0.0])] {
        let mut shell = opened(960.0, 600.0);
        command(&mut shell, OPEN_PALETTE);
        show(&shell, 960.0, 600.0);
        assert!(shell.editor().is_some());
        typed(&mut shell, query);
        assert_eq!(shell.palette.as_ref().unwrap().rows, 1, "{query}");
        press(&mut shell, NamedKey::Enter, Modifiers::NONE);
        assert!(shell.palette.is_none() && shell.editor().is_none());
        assert_eq!(widths(&mut shell), expected, "{query}");
        press(&mut shell, NamedKey::Enter, Modifiers::NONE);
        assert_eq!(widths(&mut shell), expected, "{query}");
    }
}

#[test]
fn a_window_that_opens_active_takes_text_at_once() {
    let mut shell = Shell::new(true).unwrap();
    shell.present(View::Palette, &Fixed).unwrap();
    assert!(shell.event(Event::Focus(true), &Fixed).unwrap());
    show(&shell, 960.0, 600.0);
    assert!(shell.editor().is_some());
    typed(&mut shell, "ㅁ");
    assert_eq!(shell.palette.as_ref().unwrap().rows, 5);
    send(&mut shell, Event::Focus(false));
    assert!(shell.editor().is_none());
}

#[test]
fn the_palette_closes_without_running_anything() {
    let ways: [fn(&mut Shell); 3] = [
        |shell| {
            typed(shell, "없는 명령");
            press(shell, NamedKey::Enter, Modifiers::NONE);
            assert!(shell.palette.is_some());
            assert!(show(shell, 960.0, 600.0).contains("찾은 것이 없습니다"));
            press(shell, NamedKey::Escape, Modifiers::NONE);
        },
        |shell| point(shell, PointerKind::Down, 4.0, 300.0),
        |shell| command(shell, OPEN_PALETTE),
    ];
    for close in ways {
        let mut shell = opened(960.0, 600.0);
        click(&mut shell, Area::PaletteButton, 14.0);
        assert!(shell.palette.is_some());
        close(&mut shell);
        assert!(shell.palette.is_none());
        assert_eq!(shell.focus, Area::PaletteButton);
        assert_eq!(widths(&mut shell), [240.0, 280.0]);
    }
}

#[test]
fn results_run_by_arrow_keys_and_by_clicking() {
    let mut shell = opened(960.0, 600.0);
    command(&mut shell, OPEN_PALETTE);
    typed(&mut shell, "전환");
    press(&mut shell, NamedKey::Down, Modifiers::NONE);
    press(&mut shell, NamedKey::Down, Modifiers::NONE);
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(widths(&mut shell), [0.0, 280.0]);
    command(&mut shell, OPEN_PALETTE);
    typed(&mut shell, "맥락");
    click(&mut shell, Area::Results, 14.0);
    assert!(shell.palette.is_none());
    assert_eq!(widths(&mut shell), [0.0, 0.0]);
}

#[test]
fn a_refused_input_is_explained_until_the_next_one() {
    let mut shell = opened(960.0, 600.0);
    command(&mut shell, OPEN_PALETTE);
    shell.rejected(&Error::Limit("clipboard text"));
    assert!(show(&shell, 960.0, 600.0).contains("글이 너무 깁니다"));
    typed(&mut shell, "가");
    assert!(!show(&shell, 960.0, 600.0).contains("글이 너무 깁니다"));
}

#[test]
fn only_the_demo_names_sample_projects() {
    let real = Shell::new(false).unwrap();
    assert_eq!(real.focus, Area::Tabs);
    let (real, demo) = (
        show(&real, 960.0, 600.0),
        show(&opened(960.0, 600.0), 960.0, 600.0),
    );
    for text in ["솔개", "연습장", "데모"] {
        assert!(demo.contains(text) && !real.contains(text), "{text}");
    }
    assert!(real.contains("프로젝트 없음") && real.contains("볼트 없음"));
}

#[test]
fn shortcuts_are_unique_and_unfinished_commands_stay_off() {
    let shell = opened(960.0, 600.0);
    let bindings = shell.bindings();
    let keys = bindings.iter().filter(|b| !b.key.is_empty());
    let unique: HashSet<_> = keys.clone().map(|b| (b.key, b.modifiers)).collect();
    assert_eq!(unique.len(), keys.count());
    let off = |shell: &Shell| -> Vec<&str> {
        let off = shell.bindings().into_iter().filter(|b| !b.enabled);
        off.map(|b| b.key).collect()
    };
    let nothing_open = [
        "o", "o", "", "", "s", "", "", "", "", "", "", "w", "z", "z", "a", "c", "x", "v", "", "e",
        "", "n", "", "", "", "t", "", "", "", "", "", "", "", "", "", "", "l", "l", "", "\r", ".",
        "4", "", "", "", "", "", "", "", "", "", "", "", "t", "r", "",
    ];
    assert_eq!(off(&shell), nothing_open);
    let mut shell = shell;
    shell.present(View::Edit, &Fixed).unwrap();
    assert_eq!(
        off(&shell),
        [
            "o", "o", "", "", "", "", "", "z", "z", "", "n", "", "", "", "t", "", "", "", "", "",
            "", "", "", "", "", "l", "l", "", "\r", ".", "4", "", "", "", "", "", "", "", "", "",
            "", "", "t", "r", ""
        ]
    );
    let empty = Shell::new(false).unwrap();
    assert!(
        ["n", "d", "p", "f", "3"]
            .iter()
            .all(|key| off(&empty).contains(key))
    );
}

#[test]
fn fixed_points_show_the_bar_and_panel_colors() {
    for palette in [false, true] {
        for (w, h) in [(960.0, 600.0), (1440.0, 900.0), (2560.0, 1440.0)] {
            for (dark, mode) in [(false, Mode::Light), (true, Mode::Dark)] {
                let mut shell = Shell::new(true).unwrap();
                if palette {
                    shell.present(View::Palette, &Fixed).unwrap();
                }
                let list = shell.frame(size(w, h), dark, &Fixed).unwrap();
                let theme = Theme::new(mode);
                let shade = palette.then(|| theme.shade());
                for (y, role) in [(4.0, Role::Bar), (h - 4.0, Role::Bar), (80.0, Role::Panel)] {
                    let at = Point::new(4.0, y).unwrap();
                    let fills = list.commands().iter().rev();
                    let mut colors = fills.filter_map(|command| match command {
                        Command::Fill { rect, color, .. } if rect.contains(at) => Some(*color),
                        _ => None,
                    });
                    for expected in shade.into_iter().chain([theme.color(role)]) {
                        assert_eq!(colors.next(), Some(expected), "{role:?} {mode:?}");
                    }
                }
            }
        }
    }
}

fn records(shell: &Shell) -> (String, usize) {
    let summary = &shell.flow.as_ref().unwrap().summary;
    let count = summary.list.trim_matches(|c: char| !c.is_ascii_digit());
    (summary.title.clone(), count.parse().unwrap())
}

fn spot(shell: &Shell, area: Area, text: &str) -> Point {
    let window = shell.size.get().unwrap();
    let place = shell.regions(&shell.panes, window).unwrap().get(area);
    let list = shell.frame(window, false, &Fixed).unwrap();
    let found = list.commands().iter().find_map(|command| match command {
        Command::Text {
            text: t, origin, ..
        } if t == text && place.contains(*origin) => Some(*origin),
        _ => None,
    });
    found.unwrap()
}

#[test]
fn a_demo_project_opens_on_its_flow() {
    let mut shell = opened(1440.0, 900.0);
    let shown = show(&shell, 1440.0, 900.0);
    for text in [
        "흐름",
        "시험 터미널",
        "Ghostty · 백그라운드",
        "3 명령",
        "모든 명령",
    ] {
        assert!(shown.contains(text), "{text}");
    }
    shell.move_focus(Area::Tabs, &Fixed).unwrap();
    press(&mut shell, NamedKey::Right, Modifiers::NONE);
    assert!(!show(&shell, 1440.0, 900.0).contains("모든 명령"));
    command(&mut shell, SHOW_FLOW);
    assert_eq!(shell.focus, Area::Page);
    assert!(show(&shell, 1440.0, 900.0).contains("모든 명령"));
}

#[test]
fn an_empty_window_has_no_flow_to_open() {
    let mut shell = Shell::new(false).unwrap();
    let before = show(&shell, 1440.0, 900.0);
    assert!(!before.contains("흐름"));
    assert!(before.contains("노트를 열면 보입니다"));
    let flow = shell.bindings().into_iter().find(|b| b.id == SHOW_FLOW);
    assert!(!flow.unwrap().enabled);
    command(&mut shell, SHOW_FLOW);
    assert_eq!(show(&shell, 1440.0, 900.0), before);
    command(&mut shell, OPEN_PALETTE);
    typed(&mut shell, "흐름");
    assert_eq!(shell.palette.as_ref().unwrap().rows, 0);
}

#[test]
fn the_sidebar_and_the_card_pick_the_same_part() {
    let ways = [(Area::Tree, "구현 담당"), (Area::Page, "구현 담당")];
    for (area, name) in ways {
        let mut shell = opened(1440.0, 900.0);
        assert_eq!(records(&shell), ("모든 명령".to_owned(), 17));
        press_text(&mut shell, area, name);
        assert_eq!(records(&shell), (name.to_owned(), 11), "{area:?}");
        let relations = &shell.flow.as_ref().unwrap().summary.relations;
        assert_eq!(relations.len(), 8);
        press(&mut shell, NamedKey::Escape, Modifiers::NONE);
        let cleared = if area == Area::Page { 17 } else { 11 };
        assert_eq!(records(&shell).1, cleared);
    }
}

#[test]
fn a_part_in_the_sidebar_opens_the_flow_and_a_folder_shows_everything() {
    let mut shell = opened(1440.0, 900.0);
    for _ in 0..2 {
        shell.tabs.select(START_TAB).unwrap();
        let start = show(&shell, 1440.0, 900.0);
        assert!(start.contains("열린 노트가 없습니다") && !start.contains("명령 기록"));
        press_text(&mut shell, Area::Tree, "조사 담당");
        assert_eq!(shell.tabs.selected(), Some(FLOW_TAB));
        assert_eq!(records(&shell), ("조사 담당".to_owned(), 4));
    }
    press_text(&mut shell, Area::Tree, "노트");
    assert_eq!(records(&shell), ("모든 명령".to_owned(), 17));
}

#[test]
fn a_matrix_cell_lists_exactly_its_own_records() {
    let mut shell = opened(1440.0, 900.0);
    let cells = [
        ("3 명령", "구현 담당 → 시험 터미널", 3),
        ("2 출력 실패", "시험 터미널 → 구현 담당", 2),
        ("1 권한", "조사 담당 → 연습 공간", 1),
        ("2 지시·답", "설계 담당 → 구현 담당", 2),
    ];
    for (cell, title, count) in cells {
        let at = spot(&shell, Area::Page, cell);
        point(&mut shell, PointerKind::Down, at.x(), at.y());
        point(&mut shell, PointerKind::Up, at.x(), at.y());
        assert_eq!(records(&shell), (title.to_owned(), count));
    }
    let relations = &shell.flow.as_ref().unwrap().summary.relations;
    assert_eq!(
        relations[..],
        [
            "→ 구현 담당 · 지시 1",
            "← 구현 담당 · 질문 1",
            "→ 구현 담당 · 답 1"
        ]
    );
}
