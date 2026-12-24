use kestrel_ui::{
    Areas, Builder, Command, DisplayList, Face, Font, Point, Rect, Result, Rgba, Size,
};

const INK: Rgba = Rgba::rgb(20, 20, 20);
const PAPER: Rgba = Rgba::rgb(250, 250, 250);

fn block(x: f64, y: f64, w: f64, h: f64) -> Result<Command> {
    Ok(Command::Fill {
        rect: Rect::new(x, y, w, h)?,
        radius: 0.0,
        color: INK,
    })
}

fn text(x: f64, y: f64, text: &str) -> Result<Command> {
    Ok(Command::Text {
        origin: Point::new(x, y)?,
        font: Font::new(Face::System, 10.0)?,
        color: INK,
        text: text.to_owned(),
    })
}

fn list(size: Size, commands: impl IntoIterator<Item = Command>) -> Result<DisplayList> {
    let mut out = Builder::new(size)?;
    out.push(Command::Fill {
        rect: size.rect(),
        radius: 0.0,
        color: PAPER,
    })?;
    for command in commands {
        out.push(command)?;
    }
    out.finish()
}

fn screen(commands: impl IntoIterator<Item = Command>) -> Result<DisplayList> {
    list(Size::new(400.0, 300.0)?, commands)
}

fn covers(areas: &Areas, wanted: Rect) -> bool {
    areas
        .list()
        .iter()
        .any(|area| area.intersect(wanted) == Some(wanted))
}

#[test]
fn an_equal_list_has_no_changes_and_another_size_changes_everything() -> Result<()> {
    let rows = || {
        (0..20)
            .map(|row| block(10.0, f64::from(row) * 12.0, 40.0, 10.0))
            .collect::<Result<Vec<_>>>()
    };
    let before = screen(rows()?)?;
    assert_eq!(screen(rows()?)?.changes(&before).list(), []);

    let wider = Size::new(401.0, 300.0)?;
    assert_eq!(
        list(wider, rows()?)?.changes(&before).list(),
        [wider.rect()]
    );
    Ok(())
}

#[test]
fn one_changed_line_of_text_asks_for_its_own_strip() -> Result<()> {
    let page = |word: &str| -> Result<DisplayList> {
        screen([
            text(20.0, 40.0, "첫 줄")?,
            text(20.0, 100.5, word)?,
            text(20.0, 160.0, "끝줄")?,
        ])
    };
    let areas = page("바뀐 줄")?.changes(&page("둘째 줄")?);
    assert_eq!(areas.list(), [Rect::new(10.0, 80.0, 390.0, 31.0)?]);
    Ok(())
}

#[test]
fn a_line_reaches_past_its_ends_by_its_width() -> Result<()> {
    let rule = |y: f64| -> Result<Command> {
        Ok(Command::Line {
            from: Point::new(100.0, y)?,
            to: Point::new(200.0, y)?,
            width: 4.0,
            color: INK,
        })
    };
    let areas = screen([rule(50.0)?])?.changes(&screen([])?);
    assert_eq!(areas.list(), [Rect::new(97.0, 47.0, 106.0, 6.0)?]);
    Ok(())
}

#[test]
fn far_changes_stay_apart_and_touching_ones_join() -> Result<()> {
    let before = screen([block(0.0, 0.0, 400.0, 2.0)?])?;
    let with = |commands: [Command; 2]| -> Result<Areas> {
        let line = block(0.0, 0.0, 400.0, 2.0)?;
        Ok(screen([line].into_iter().chain(commands))?.changes(&before))
    };
    let (near, far) = (
        block(10.0, 10.0, 20.0, 20.0)?,
        block(300.0, 200.0, 20.0, 20.0)?,
    );
    assert_eq!(
        with([near.clone(), far])?.list(),
        [
            Rect::new(10.0, 10.0, 20.0, 20.0)?,
            Rect::new(300.0, 200.0, 20.0, 20.0)?
        ]
    );
    assert_eq!(
        with([near, block(25.0, 25.0, 20.0, 20.0)?])?.list(),
        [Rect::new(10.0, 10.0, 35.0, 35.0)?]
    );
    Ok(())
}

#[test]
fn an_inserted_row_asks_only_for_what_moved_or_appeared() -> Result<()> {
    let row = |at: u32| block(10.0, f64::from(at) * 12.0, 40.0, 10.0);
    let before = screen(
        (0..20)
            .filter(|at| *at != 7)
            .map(row)
            .collect::<Result<Vec<_>>>()?,
    )?;
    let after = screen((0..20).map(row).collect::<Result<Vec<_>>>()?)?;
    let gap = Rect::new(10.0, 84.0, 40.0, 10.0)?;
    assert_eq!(after.changes(&before).list(), [gap]);
    assert_eq!(before.changes(&after).list(), [gap]);
    Ok(())
}

#[test]
fn swapping_two_overlapping_blocks_repaints_them() -> Result<()> {
    let (low, high) = (
        block(10.0, 10.0, 60.0, 60.0)?,
        block(40.0, 40.0, 60.0, 60.0)?,
    );
    let before = screen([low.clone(), high.clone()])?;
    let areas = screen([high, low])?.changes(&before);
    assert!(
        covers(&areas, Rect::new(40.0, 40.0, 30.0, 30.0)?),
        "{areas:?}"
    );
    Ok(())
}

#[test]
fn a_moved_clip_repaints_what_it_hid_and_what_it_shows() -> Result<()> {
    let clipped = |clip: Rect| {
        screen([
            Command::PushClip(clip),
            block(0.0, 0.0, 400.0, 300.0)?,
            Command::PopClip,
            block(390.0, 290.0, 10.0, 10.0)?,
        ])
    };
    let before = clipped(Rect::new(20.0, 20.0, 50.0, 50.0)?)?;
    let after = clipped(Rect::new(200.0, 100.0, 50.0, 50.0)?)?;
    assert_eq!(
        after.changes(&before).list(),
        [
            Rect::new(20.0, 20.0, 50.0, 50.0)?,
            Rect::new(200.0, 100.0, 50.0, 50.0)?
        ]
    );
    Ok(())
}

#[test]
fn what_a_clip_hides_is_never_asked_for() -> Result<()> {
    let hidden = |x: f64| {
        screen([
            Command::PushClip(Rect::new(20.0, 20.0, 50.0, 50.0)?),
            block(x, 200.0, 30.0, 30.0)?,
            Command::PopClip,
        ])
    };
    assert_eq!(hidden(90.0)?.changes(&hidden(10.0)?).list(), []);
    Ok(())
}

#[test]
fn many_scattered_changes_become_a_few_areas_that_cover_them_all() -> Result<()> {
    let places = || (0..64).map(|at| (f64::from(at % 8) * 50.0, f64::from(at / 8) * 36.0));
    let blocks = places().map(|(x, y)| block(x, y, 10.0, 10.0));
    let areas = screen(blocks.collect::<Result<Vec<_>>>()?)?.changes(&screen([])?);
    assert!(areas.list().len() <= 16, "{areas:?}");
    for (x, y) in places() {
        assert!(
            covers(&areas, Rect::new(x, y, 10.0, 10.0)?),
            "{x} {y} {areas:?}"
        );
    }
    Ok(())
}

#[test]
fn a_piece_that_bridges_others_joins_them_all() -> Result<()> {
    let mut areas = Areas::default();
    for x in [0.0, 40.0, 80.0, 200.0] {
        areas.add(Rect::new(x, 0.0, 20.0, 20.0)?);
    }
    areas.add(Rect::new(10.0, 5.0, 80.0, 5.0)?);
    assert_eq!(
        areas.list(),
        [
            Rect::new(200.0, 0.0, 20.0, 20.0)?,
            Rect::new(0.0, 0.0, 100.0, 20.0)?
        ]
    );
    assert_eq!(areas.around(), Some(Rect::new(0.0, 0.0, 220.0, 20.0)?));
    Ok(())
}

#[test]
fn pieces_are_sparse_while_they_fill_less_than_half_of_the_area_around_them() -> Result<()> {
    let pair = |width: f64| -> Result<Areas> {
        let mut areas = Areas::from(Rect::new(0.0, 0.0, width, 10.0)?);
        areas.add(Rect::new(100.0 - width, 0.0, width, 10.0)?);
        Ok(areas)
    };
    assert!(pair(24.0)?.is_sparse());
    assert!(!pair(25.0)?.is_sparse());
    assert!(!Areas::from(Rect::new(0.0, 0.0, 5.0, 5.0)?).is_sparse());
    assert!(Areas::default().is_sparse());
    Ok(())
}
