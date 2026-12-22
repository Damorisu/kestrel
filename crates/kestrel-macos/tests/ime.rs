use kestrel_macos::{CoreMeasure, EditorSnapshot, Error, Ime};
use kestrel_sys::apple::{
    Canvas, InputReply, InputRequest, Main, Point, Range16, Rect, Size, View, Window, pool,
};
use kestrel_ui::{EditState, Face, Font, Rect as Area};
use std::rc::Rc;

struct Content;

impl View for Content {
    fn draw(&self, _: &Main, _: &mut Canvas<'_>, _: Rect) {}
    fn changed(&self, _: &Main, _: Size, _: f64, _: bool) {}
}

fn caret_round_trip(main: &Main) -> Result<(), Error> {
    let size = Size {
        width: 320.,
        height: 240.,
    };
    let window = Window::new(main, size, size, Rc::new(Content))?;
    let measure = CoreMeasure::new()?;
    let snapshot = EditorSnapshot::new(
        &EditState::new("𐐀한")?,
        Font::new(Face::System, 16.)?,
        Area::new(10., 5., 250., 60.)?,
        32.,
        3.,
    )?;
    let caret = Range16 {
        location: 2,
        length: 0,
    };
    let (InputReply::FirstRect { screen, actual }, None) =
        Ime::handle(&snapshot, InputRequest::FirstRect(caret), &measure)?
    else {
        return Err(Error::Invalid("caret"));
    };
    assert_eq!(actual, caret);
    let screen = window.to_screen(main, screen)?;
    let middle = Point {
        x: screen.origin.x,
        y: screen.origin.y + screen.size.height / 2.,
    };
    let point = window.from_screen(main, middle)?;
    let (reply, _) = Ime::handle(&snapshot, InputRequest::CharacterIndex(point), &measure)?;
    assert!(reply == InputReply::CharacterIndex(caret.location));
    Ok(())
}

fn main() -> Result<(), Error> {
    let main = Main::get()?;
    pool(|_| caret_round_trip(&main))
}
