use super::*;
use crate::Binding;

type Log = Rc<RefCell<Vec<String>>>;

struct Placed {
    placement: Option<String>,
    log: Log,
}

impl Client for Placed {
    fn frame(&self, s: Size, _: bool, _: &dyn Measure) -> Result<DisplayList> {
        Ok(solid_list(s, LIGHT_BG))
    }
    fn bindings(&self) -> Vec<Binding> {
        vec![Binding {
            id: Binding::OPEN_FOLDER,
            menu: "파일",
            title: "볼트 열기",
            key: "o",
            modifiers: kestrel_ui::Modifiers::NONE,
            enabled: true,
        }]
    }
    fn folder(&mut self, _: u16, path: PathBuf, _: &dyn Measure) -> Result<()> {
        self.log
            .borrow_mut()
            .push(format!("folder {}", path.display()));
        self.placement = Some("200 90 1000 700 0 0 1728 1084".to_owned());
        Ok(())
    }
    fn placement(&self) -> Option<String> {
        self.placement.clone()
    }
    fn placed(&mut self, frame: Option<String>) {
        self.log.borrow_mut().push(format!("placed {frame:?}"));
    }
    fn closing(&mut self) {
        self.log.borrow_mut().push("closing".to_owned());
    }
}

fn run(
    placement: Option<&str>,
    script: impl Fn(&FakeToken, &Rc<Controller<FakeHost>>) + 'static,
) -> (Vec<String>, Vec<String>) {
    let log = Log::default();
    let client = Placed {
        placement: placement.map(str::to_owned),
        log: Rc::clone(&log),
    };
    let host = FakeHost::new(move |m, c| {
        c.launched(m);
        script(m, c);
        Ok(())
    });
    let options = WindowOptions {
        initial: size(320.0, 240.0),
        min: size(200.0, 200.0),
        dark: None,
    };
    run_with(host.clone(), options, Box::new(client)).unwrap();
    let moves = host.0.borrow().events.clone();
    let moves = moves.into_iter().filter(|event| {
        let shown = event == "center" || event == "show";
        shown || event.starts_with("restore")
    });
    (moves.collect(), log.take())
}

#[test]
fn the_window_opens_in_the_middle_or_where_it_was_left() {
    let (moves, _) = run(None, |_, _| ());
    assert_eq!(moves, ["center", "show"]);
    let left = "33 77 1440 932 0 0 1728 1084 ";
    let (moves, _) = run(Some(left), |_, _| ());
    assert_eq!(moves, ["center", &format!("restore {left}"), "show"]);
}

#[test]
fn a_place_that_is_not_eight_numbers_is_ignored() {
    for broken in [
        "",
        "33 77 1440 932 0 0 1728",
        "33 77 1440 932 0 0 1728 1084 1",
        "33 77 1440 932 0 0 1728 NaN",
        "33 77 1440 inf 0 0 1728 1084",
        "33 77 1440 932 0 0 1728 높이",
    ] {
        let (moves, _) = run(Some(broken), |_, _| ());
        assert_eq!(moves, ["center", "show"], "{broken:?}");
    }
}

#[test]
fn a_window_from_a_missing_screen_comes_fully_inside() {
    let cases = [
        ("-440 133 1200 800", "0 133 1200 800"),
        ("1600 900 1200 800", "528 284 1200 800"),
        ("100 -50 1200 800", "100 0 1200 800"),
        ("100 200 1728 1200", "0 -116 1728 1200"),
    ];
    for (left, inside) in cases {
        let (moves, _) = run(Some(&format!("{left} 0 0 2560 1440")), |_, _| ());
        let moved = format!("restore {left} 0 0 2560 1440");
        let brought = format!("restore {inside} {SCREEN}");
        assert_eq!(moves, ["center", &moved, &brought, "show"]);
        let (moves, _) = run(Some(&format!("{left} {SCREEN}")), |_, _| ());
        let kept = format!("restore {left} {SCREEN}");
        assert_eq!(moves, ["center", &kept, "show"]);
    }
}

#[test]
fn the_place_is_told_before_another_folder_opens_and_before_closing() {
    let (moves, log) = run(None, |m, c| {
        c.host.0.borrow_mut().frame = Some("1 2 3 4 0 0 1728 1084 ".to_owned());
        c.host.0.borrow_mut().folder_hook =
            Some(Box::new(|_, _, _| Ok(Some(PathBuf::from("/tmp/other")))));
        c.command(m, Binding::OPEN_FOLDER, false);
        c.host.0.borrow_mut().frame = None;
        c.terminating(m);
    });
    let other = "restore 200 90 1000 700 0 0 1728 1084";
    assert_eq!(moves, ["center", "show", other]);
    let expected = [
        "placed Some(\"1 2 3 4 0 0 1728 1084 \")",
        "folder /tmp/other",
        "placed None",
        "closing",
    ];
    assert_eq!(log, expected);
}
