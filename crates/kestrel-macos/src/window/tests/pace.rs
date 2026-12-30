use super::*;

const SIDE: (u32, u32) = (320, 240);

struct Page {
    word: Rc<Cell<u32>>,
    is_busy: Rc<Cell<bool>>,
}

impl Page {
    fn turn(&self) {
        self.word.set(self.word.get() + 1);
    }
}

impl Client for Page {
    fn frame(&self, s: Size, _: bool, _: &dyn Measure) -> Result<DisplayList> {
        let mut out = Builder::new(s)?;
        out.push(Command::Fill {
            rect: s.rect(),
            radius: 0.0,
            color: LIGHT_BG,
        })?;
        let lines = [
            (40.0, "머리글".to_owned()),
            (120.0, self.word.get().to_string()),
        ];
        for (y, text) in lines {
            out.push(Command::Text {
                origin: pt(20.0, y),
                font: font(Face::System, 10.0),
                color: DARK_BG,
                text,
            })?;
        }
        Ok(out.finish()?)
    }
    fn event(&mut self, event: Event, _: &dyn Measure) -> Result<bool> {
        if matches!(event, Event::Focus(true)) {
            self.turn();
        }
        Ok(true)
    }
    fn badge(&self) -> usize {
        usize::from(self.is_busy.get())
    }
    fn wake(&self) -> Option<Duration> {
        self.is_busy.get().then_some(Duration::from_millis(1))
    }
    fn tick(&mut self, _: &dyn Measure) -> Result<bool> {
        if self.is_busy.get() {
            self.turn();
        }
        Ok(self.is_busy.get())
    }
}

struct Desk {
    word: Rc<Cell<u32>>,
    is_busy: Rc<Cell<bool>>,
}

fn on_page(script: impl Fn(&FakeToken, &Rc<Controller<FakeHost>>, &Desk) + 'static) -> Result<()> {
    let (word, is_busy) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
    let page = Page {
        word: Rc::clone(&word),
        is_busy: Rc::clone(&is_busy),
    };
    let desk = Desk { word, is_busy };
    let host = FakeHost::new(move |m, c| {
        c.launched(m);
        draw_to_png(c, m, SIDE.0, SIDE.1, 1);
        script(m, c, &desk);
        Ok(())
    });
    let options = WindowOptions {
        initial: size(320.0, 240.0),
        min: size(200.0, 200.0),
        dark: None,
    };
    run_with(host, options, Box::new(page))
}

fn asked(c: &Controller<FakeHost>, act: impl FnOnce()) -> Vec<SysRect> {
    c.host.0.borrow_mut().areas.clear();
    act();
    c.host.0.borrow().areas.clone()
}

fn refreshes(
    m: &FakeToken,
    c: &Rc<Controller<FakeHost>>,
    span: Duration,
    is_visible: bool,
) -> usize {
    let until = c.host.now() + span;
    let mut count = 0;
    while let Some((delay, fire)) = pop_timer(&c.host) {
        let now = c.host.now() + delay;
        if now > until {
            c.host.0.borrow_mut().timers.push((delay, fire));
            break;
        }
        c.host.0.borrow_mut().clock = now;
        let is_asked = !asked(c, || fire(m)).is_empty();
        if is_asked && is_visible {
            draw_to_png(c, m, SIDE.0, SIDE.1, 1);
        }
        count += usize::from(is_asked);
    }
    count
}

#[test]
fn a_changed_word_asks_only_for_its_own_line() -> Result<()> {
    on_page(|m, c, _| {
        let areas = asked(c, || {
            c.event(m, NativeEvent::Focus(true), false);
        });
        assert_eq!(areas, [to_sys_rect(rect(10.0, 100.0, 310.0, 30.0))]);
    })
}

#[test]
fn the_dock_is_told_only_when_the_count_changes() -> Result<()> {
    on_page(|m, c, desk| {
        for (is_busy, expected) in [
            (false, [].as_slice()),
            (true, &["badge:1"]),
            (true, &["badge:1"]),
            (false, &["badge:1", "badge:0"]),
        ] {
            desk.is_busy.set(is_busy);
            c.arm(m);
            let state = c.host.0.borrow();
            let events = state.events.iter().map(String::as_str);
            let told: Vec<_> = events.filter(|event| event.starts_with("badge")).collect();
            assert_eq!(told, expected);
        }
    })
}

#[test]
fn an_unchanged_page_asks_for_nothing() -> Result<()> {
    on_page(|m, c, _| {
        let areas = asked(c, || {
            c.event(m, NativeEvent::Focus(false), false);
        });
        assert_eq!(areas, []);
    })
}

#[test]
fn a_busy_page_is_refreshed_ten_times_a_second_and_ends_up_to_date() -> Result<()> {
    on_page(|m, c, desk| {
        desk.is_busy.set(true);
        c.arm(m);
        let busy = refreshes(m, c, Duration::from_secs(2), true);
        assert!((19..=21).contains(&busy), "{busy}");
        assert!(desk.word.get() > 1000);

        desk.is_busy.set(false);
        refreshes(m, c, Duration::from_secs(1), true);
        let last = c.state.borrow().screen.shown();
        assert_eq!(last.as_deref(), c.compose().unwrap().as_ref());
        assert!(c.host.0.borrow().timers.is_empty());
    })
}

#[test]
fn a_key_press_is_shown_at_once_between_automatic_refreshes() -> Result<()> {
    on_page(|m, c, desk| {
        desk.is_busy.set(true);
        c.arm(m);
        refreshes(m, c, Duration::from_millis(150), true);
        let areas = asked(c, || {
            c.event(m, NativeEvent::Focus(true), false);
        });
        assert_eq!(areas.len(), 1);
        let shown = c.state.borrow().screen.shown();
        assert_eq!(shown.as_deref(), c.compose().unwrap().as_ref());
    })
}

#[test]
fn a_window_nobody_sees_is_refreshed_once_a_second() -> Result<()> {
    on_page(|m, c, desk| {
        desk.is_busy.set(true);
        c.arm(m);
        let unseen = refreshes(m, c, Duration::from_secs(5), false);
        assert!((5..=6).contains(&unseen), "{unseen}");
    })
}

#[test]
fn only_the_asked_pieces_are_painted_when_they_add_up_to_the_dirty_area() {
    let whole = rect(0.0, 0.0, 320.0, 240.0);
    let (top, low) = (rect(10.0, 10.0, 20.0, 20.0), rect(200.0, 200.0, 20.0, 20.0));
    let around = rect(10.0, 10.0, 210.0, 210.0);
    let asked = |pieces: [Rect; 2]| {
        let mut screen = Screen::default();
        pieces.into_iter().for_each(|piece| screen.ask(piece));
        screen
    };
    let painted = |mut screen: Screen, dirty| screen.answer(dirty, whole);
    assert_eq!(painted(asked([top, low]), around).list(), [top, low]);
    assert_eq!(painted(asked([top, low]), whole).list(), [whole]);
    assert_eq!(painted(asked([top, low]), top).list(), [top]);

    let mut late = asked([top, low]);
    late.answer(top, whole);
    assert_eq!(painted(late, around).list(), [around]);

    let halves = [rect(0.0, 0.0, 100.0, 40.0), rect(0.0, 50.0, 100.0, 50.0)];
    let dense = rect(0.0, 0.0, 100.0, 100.0);
    assert_eq!(painted(asked(halves), dense).list(), [dense]);
}
