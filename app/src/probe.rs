use kestrel_macos::{Client, EditorSnapshot, Result};
use kestrel_ui::{
    Builder, Command, DisplayList, Edit, EditState, Event, Face, Font, Measure, Point,
    PointerButton, PointerKind, Rect, Rgba, Size,
};
use std::cell::Cell;

const MARGIN: f64 = 16.0;
const BANNER_Y: f64 = 16.0;
const BANNER_HEIGHT: f64 = 32.0;
const TITLE: &str = "한글 입력";
const TITLE_TOP: f64 = 64.0;
const INPUT_TOP: f64 = 104.0;
const FONT_PT: f64 = 20.0;
const UNDERLINE_OFFSET: f64 = 2.0;
const LINE_WIDTH: f64 = 1.0;
const CARET_WIDTH: f64 = 2.0;

#[derive(Clone, Copy)]
struct Colors {
    bg: Rgba,
    text: Rgba,
    focus: Rgba,
    selection: Rgba,
}

const LIGHT: Colors = Colors {
    bg: Rgba::rgb(0xFF, 0xFF, 0xFF),
    text: Rgba::rgb(0x0B, 0x0B, 0x0B),
    focus: Rgba::rgb(0x0F, 0x4A, 0x96),
    selection: Rgba::rgb(0xDB, 0xEA, 0xFE),
};

const DARK: Colors = Colors {
    bg: Rgba::rgb(0x0B, 0x0B, 0x0B),
    text: Rgba::rgb(0xF5, 0xF5, 0xF5),
    focus: Rgba::rgb(0x51, 0x9C, 0xED),
    selection: Rgba::rgb(0x36, 0x36, 0x36),
};

#[derive(Clone, Copy)]
struct InputLayout {
    font: Font,
    rect: Rect,
    baseline: f64,
    title_baseline: f64,
}

fn input_layout(size: Size, measure: &dyn Measure) -> kestrel_ui::Result<InputLayout> {
    let font = Font::new(Face::System, FONT_PT)?;
    let metrics = measure.metrics(font, "")?;
    let line_height = metrics.ascent + metrics.descent + metrics.leading;
    let rect = Rect::new(MARGIN, INPUT_TOP, size.w() - MARGIN * 2.0, line_height)?;
    let baseline_offset = metrics.ascent + metrics.leading * 0.5;
    Ok(InputLayout {
        font,
        rect,
        baseline: INPUT_TOP + baseline_offset,
        title_baseline: TITLE_TOP + baseline_offset,
    })
}

pub(crate) struct Probe {
    edit: EditState,
    focused: bool,
    layout: Cell<Option<InputLayout>>,
}

impl Probe {
    pub(crate) fn new() -> Self {
        Self {
            edit: EditState::default(),
            focused: true,
            layout: Cell::new(None),
        }
    }
}

impl Client for Probe {
    fn event(&mut self, event: Event, measure: &dyn Measure) -> Result<bool> {
        match event {
            Event::Edit(edit) => self.edit.apply(edit)?,
            Event::Focus(focused) if focused != self.focused => {
                self.focused = focused;
                self.edit.apply(Edit::Unmark)?;
            }
            Event::Pointer(pointer)
                if pointer.kind() == PointerKind::Down
                    && pointer.button() == Some(PointerButton::Left) =>
            {
                let position = pointer.position();
                let Some(layout) = self.layout.get().filter(|l| l.rect.contains(position)) else {
                    return Ok(false);
                };
                let x = position.x() - layout.rect.x();
                let offset = measure.hit(layout.font, self.edit.text(), x)?;
                self.focused = true;
                self.edit.apply(Edit::Select(offset..offset))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn editor(&self) -> Option<EditorSnapshot> {
        let layout = self.layout.get().filter(|_| self.focused)?;
        EditorSnapshot::new(&self.edit, layout.font, layout.rect, layout.baseline, 0.0).ok()
    }

    fn frame(&self, size: Size, dark: bool, measure: &dyn Measure) -> Result<DisplayList> {
        let colors = if dark { DARK } else { LIGHT };
        let layout = input_layout(size, measure)?;
        let content_w = layout.rect.w();

        let mut builder = Builder::new(size)?;
        builder.push(Command::Fill {
            rect: Rect::new(0.0, 0.0, size.w(), size.h())?,
            radius: 0.0,
            color: colors.bg,
        })?;
        builder.push(Command::Fill {
            rect: Rect::new(MARGIN, BANNER_Y, content_w, BANNER_HEIGHT)?,
            radius: 0.0,
            color: colors.focus,
        })?;
        builder.push(Command::Text {
            origin: Point::new(MARGIN, layout.title_baseline)?,
            font: layout.font,
            color: colors.text,
            text: TITLE.to_owned(),
        })?;

        let text = self.edit.text();
        let selection = self.edit.selection();
        builder.push(Command::PushClip(layout.rect))?;
        if selection.start < selection.end {
            let start_x = measure.x(layout.font, text, selection.start)?;
            let end_x = measure.x(layout.font, text, selection.end)?;
            builder.push(Command::Fill {
                rect: Rect::new(
                    layout.rect.x() + start_x.min(end_x),
                    layout.rect.y(),
                    (end_x - start_x).abs(),
                    layout.rect.h(),
                )?,
                radius: 0.0,
                color: colors.selection,
            })?;
        }
        if !text.is_empty() {
            builder.push(Command::Text {
                origin: Point::new(layout.rect.x(), layout.baseline)?,
                font: layout.font,
                color: colors.text,
                text: text.to_owned(),
            })?;
        }
        if let Some(marked) = self.edit.marked() {
            let start_x = measure.x(layout.font, text, marked.start)?;
            let end_x = measure.x(layout.font, text, marked.end)?;
            let underline_y = (layout.baseline + UNDERLINE_OFFSET).min(layout.rect.bottom() - 1.0);
            builder.push(Command::Line {
                from: Point::new(layout.rect.x() + start_x, underline_y)?,
                to: Point::new(layout.rect.x() + end_x, underline_y)?,
                width: LINE_WIDTH,
                color: colors.focus,
            })?;
        }
        if self.focused && selection.start == selection.end {
            let caret_x = measure.x(layout.font, text, selection.end)?;
            builder.push(Command::Fill {
                rect: Rect::new(
                    layout.rect.x() + caret_x,
                    layout.rect.y(),
                    CARET_WIDTH,
                    layout.rect.h(),
                )?,
                radius: 0.0,
                color: colors.focus,
            })?;
        }
        builder.push(Command::PopClip)?;
        builder.push(Command::Line {
            from: Point::new(layout.rect.x(), layout.rect.bottom())?,
            to: Point::new(layout.rect.right(), layout.rect.bottom())?,
            width: LINE_WIDTH,
            color: colors.text,
        })?;
        let list = builder.finish()?;
        self.layout.set(Some(layout));
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_macos::Ime;
    use kestrel_sys::apple::{InputReply, InputRequest, NS_NOT_FOUND, Range16};
    use kestrel_ui::{Fixed, Key, KeyEvent, KeyState, Modifiers, NamedKey, PointerEvent};

    fn snap(probe: &Probe, size: Size, dark: bool) -> String {
        probe.frame(size, dark, &Fixed).unwrap().snapshot()
    }

    #[test]
    fn probe_fixed_snapshots_cover_empty_compose_commit_selection_and_themes() {
        let size = Size::new(400.0, 240.0).unwrap();
        let mut probe = Probe::new();

        assert_eq!(
            snap(&probe, size, false),
            concat!(
                "display 1 400.000 240.000\n",
                "fill 0.000 0.000 400.000 240.000 0.000 #FFFFFFFF\n",
                "fill 16.000 16.000 368.000 32.000 0.000 #0F4A96FF\n",
                "text 16.000 76.000 system 20.000 #0B0B0BFF \"한글 입력\"\n",
                "clip 16.000 104.000 368.000 16.000\n",
                "fill 16.000 104.000 2.000 16.000 0.000 #0F4A96FF\n",
                "pop\n",
                "line 16.000 120.000 384.000 120.000 1.000 #0B0B0BFF\n",
            )
        );
        assert_eq!(
            snap(&probe, size, true),
            concat!(
                "display 1 400.000 240.000\n",
                "fill 0.000 0.000 400.000 240.000 0.000 #0B0B0BFF\n",
                "fill 16.000 16.000 368.000 32.000 0.000 #519CEDFF\n",
                "text 16.000 76.000 system 20.000 #F5F5F5FF \"한글 입력\"\n",
                "clip 16.000 104.000 368.000 16.000\n",
                "fill 16.000 104.000 2.000 16.000 0.000 #519CEDFF\n",
                "pop\n",
                "line 16.000 120.000 384.000 120.000 1.000 #F5F5F5FF\n",
            )
        );

        for syllable in ["ㅎ", "하", "한"] {
            assert!(
                probe
                    .event(
                        Event::Edit(Edit::Mark {
                            text: syllable.to_owned(),
                            selected: syllable.len()..syllable.len(),
                            replace: None,
                        }),
                        &Fixed,
                    )
                    .unwrap()
            );
            assert_eq!(
                snap(&probe, size, false),
                format!(
                    concat!(
                        "display 1 400.000 240.000\n",
                        "fill 0.000 0.000 400.000 240.000 0.000 #FFFFFFFF\n",
                        "fill 16.000 16.000 368.000 32.000 0.000 #0F4A96FF\n",
                        "text 16.000 76.000 system 20.000 #0B0B0BFF \"한글 입력\"\n",
                        "clip 16.000 104.000 368.000 16.000\n",
                        "text 16.000 116.000 system 20.000 #0B0B0BFF \"{syllable}\"\n",
                        "line 16.000 118.000 24.000 118.000 1.000 #0F4A96FF\n",
                        "fill 24.000 104.000 2.000 16.000 0.000 #0F4A96FF\n",
                        "pop\n",
                        "line 16.000 120.000 384.000 120.000 1.000 #0B0B0BFF\n",
                    ),
                    syllable = syllable
                )
            );
        }

        assert!(
            probe
                .event(
                    Event::Edit(Edit::Insert {
                        text: "한".to_owned(),
                        replace: None,
                    }),
                    &Fixed,
                )
                .unwrap()
        );
        assert_eq!(
            snap(&probe, size, false),
            concat!(
                "display 1 400.000 240.000\n",
                "fill 0.000 0.000 400.000 240.000 0.000 #FFFFFFFF\n",
                "fill 16.000 16.000 368.000 32.000 0.000 #0F4A96FF\n",
                "text 16.000 76.000 system 20.000 #0B0B0BFF \"한글 입력\"\n",
                "clip 16.000 104.000 368.000 16.000\n",
                "text 16.000 116.000 system 20.000 #0B0B0BFF \"한\"\n",
                "fill 24.000 104.000 2.000 16.000 0.000 #0F4A96FF\n",
                "pop\n",
                "line 16.000 120.000 384.000 120.000 1.000 #0B0B0BFF\n",
            )
        );
        assert_eq!(
            snap(&probe, size, true),
            concat!(
                "display 1 400.000 240.000\n",
                "fill 0.000 0.000 400.000 240.000 0.000 #0B0B0BFF\n",
                "fill 16.000 16.000 368.000 32.000 0.000 #519CEDFF\n",
                "text 16.000 76.000 system 20.000 #F5F5F5FF \"한글 입력\"\n",
                "clip 16.000 104.000 368.000 16.000\n",
                "text 16.000 116.000 system 20.000 #F5F5F5FF \"한\"\n",
                "fill 24.000 104.000 2.000 16.000 0.000 #519CEDFF\n",
                "pop\n",
                "line 16.000 120.000 384.000 120.000 1.000 #F5F5F5FF\n",
            )
        );

        assert!(
            probe
                .event(Event::Edit(Edit::Select(0.."한".len())), &Fixed)
                .unwrap()
        );
        assert_eq!(
            snap(&probe, size, false),
            concat!(
                "display 1 400.000 240.000\n",
                "fill 0.000 0.000 400.000 240.000 0.000 #FFFFFFFF\n",
                "fill 16.000 16.000 368.000 32.000 0.000 #0F4A96FF\n",
                "text 16.000 76.000 system 20.000 #0B0B0BFF \"한글 입력\"\n",
                "clip 16.000 104.000 368.000 16.000\n",
                "fill 16.000 104.000 8.000 16.000 0.000 #DBEAFEFF\n",
                "text 16.000 116.000 system 20.000 #0B0B0BFF \"한\"\n",
                "pop\n",
                "line 16.000 120.000 384.000 120.000 1.000 #0B0B0BFF\n",
            )
        );
        assert_eq!(
            snap(&probe, size, true),
            concat!(
                "display 1 400.000 240.000\n",
                "fill 0.000 0.000 400.000 240.000 0.000 #0B0B0BFF\n",
                "fill 16.000 16.000 368.000 32.000 0.000 #519CEDFF\n",
                "text 16.000 76.000 system 20.000 #F5F5F5FF \"한글 입력\"\n",
                "clip 16.000 104.000 368.000 16.000\n",
                "fill 16.000 104.000 8.000 16.000 0.000 #363636FF\n",
                "text 16.000 116.000 system 20.000 #F5F5F5FF \"한\"\n",
                "pop\n",
                "line 16.000 120.000 384.000 120.000 1.000 #F5F5F5FF\n",
            )
        );

        assert!(
            probe
                .event(Event::Edit(Edit::Select("한".len().."한".len())), &Fixed,)
                .unwrap()
        );
        assert!(
            probe
                .event(
                    Event::Edit(Edit::Mark {
                        text: "글".to_owned(),
                        selected: "글".len().."글".len(),
                        replace: None,
                    }),
                    &Fixed,
                )
                .unwrap()
        );
        assert_eq!(
            snap(&probe, size, true),
            concat!(
                "display 1 400.000 240.000\n",
                "fill 0.000 0.000 400.000 240.000 0.000 #0B0B0BFF\n",
                "fill 16.000 16.000 368.000 32.000 0.000 #519CEDFF\n",
                "text 16.000 76.000 system 20.000 #F5F5F5FF \"한글 입력\"\n",
                "clip 16.000 104.000 368.000 16.000\n",
                "text 16.000 116.000 system 20.000 #F5F5F5FF \"한글\"\n",
                "line 24.000 118.000 32.000 118.000 1.000 #519CEDFF\n",
                "fill 32.000 104.000 2.000 16.000 0.000 #519CEDFF\n",
                "pop\n",
                "line 16.000 120.000 384.000 120.000 1.000 #F5F5F5FF\n",
            )
        );
    }

    #[test]
    fn probe_events_handle_pointer_hit_rejected_edit_focus_and_ignore_enter_escape() {
        let size = Size::new(400.0, 240.0).unwrap();
        let mut probe = Probe::new();
        let _ = probe.frame(size, false, &Fixed).unwrap();

        assert!(
            probe
                .event(
                    Event::Edit(Edit::Insert {
                        text: "가나다".to_owned(),
                        replace: None,
                    }),
                    &Fixed,
                )
                .unwrap()
        );
        assert_eq!(probe.edit.selection(), 9..9);

        let inside = PointerEvent::new(
            PointerKind::Down,
            Point::new(25.0, 110.0).unwrap(),
            Some(PointerButton::Left),
            1,
        )
        .unwrap();
        assert!(probe.event(Event::Pointer(inside), &Fixed).unwrap());
        assert_eq!(probe.edit.selection(), 3..3);

        let outside = PointerEvent::new(
            PointerKind::Down,
            Point::new(25.0, 20.0).unwrap(),
            Some(PointerButton::Left),
            1,
        )
        .unwrap();
        assert!(!probe.event(Event::Pointer(outside), &Fixed).unwrap());
        assert_eq!(probe.edit.selection(), 3..3);

        let _ = probe
            .frame(Size::new(200.0, 200.0).unwrap(), false, &Fixed)
            .unwrap();
        let past_right_margin = PointerEvent::new(
            PointerKind::Down,
            Point::new(190.0, 110.0).unwrap(),
            Some(PointerButton::Left),
            1,
        )
        .unwrap();
        assert!(
            !probe
                .event(Event::Pointer(past_right_margin), &Fixed)
                .unwrap()
        );
        assert_eq!(probe.edit.selection(), 3..3);

        let right_click = PointerEvent::new(
            PointerKind::Down,
            Point::new(16.0, 110.0).unwrap(),
            Some(PointerButton::Right),
            1,
        )
        .unwrap();
        assert!(!probe.event(Event::Pointer(right_click), &Fixed).unwrap());
        assert_eq!(probe.edit.selection(), 3..3);

        for named in [NamedKey::Enter, NamedKey::Escape] {
            let key =
                KeyEvent::new(Key::Named(named), KeyState::Down, false, Modifiers::NONE).unwrap();
            assert!(!probe.event(Event::Key(key), &Fixed).unwrap());
            assert_eq!(probe.edit.text(), "가나다");
            assert_eq!(probe.edit.selection(), 3..3);
        }

        let bad_edit = Event::Edit(Edit::Insert {
            text: "a\nb".to_owned(),
            replace: None,
        });
        assert!(probe.event(bad_edit, &Fixed).is_err());
        assert_eq!(probe.edit.text(), "가나다");
        assert_eq!(probe.edit.selection(), 3..3);

        assert!(probe.event(Event::Focus(false), &Fixed).unwrap());
        assert!(!probe.event(Event::Focus(false), &Fixed).unwrap());
        let unfocused = snap(&probe, size, false);
        assert!(!unfocused.contains("fill 24.000 104.000 2.000 16.000"));
        assert!(probe.event(Event::Focus(true), &Fixed).unwrap());
        let refocused = snap(&probe, size, false);
        assert!(refocused.contains("fill 24.000 104.000 2.000 16.000"));
    }

    #[test]
    fn failed_frame_preserves_last_input_layout() {
        struct FailedCaret;
        impl Measure for FailedCaret {
            fn metrics(&self, font: Font, text: &str) -> kestrel_ui::Result<kestrel_ui::Metrics> {
                Fixed.metrics(font, text)
            }
            fn x(&self, _: Font, _: &str, _: usize) -> kestrel_ui::Result<f64> {
                Err(kestrel_ui::Error::Invalid("caret"))
            }
            fn hit(&self, font: Font, text: &str, x: f64) -> kestrel_ui::Result<usize> {
                Fixed.hit(font, text, x)
            }
        }
        let probe = Probe::new();
        let size = Size::new(200.0, 200.0).unwrap();
        assert!(probe.frame(size, false, &FailedCaret).is_err());
        assert!(probe.editor().is_none());
        snap(&probe, Size::new(400.0, 240.0).unwrap(), false);
        assert!(probe.frame(size, false, &FailedCaret).is_err());
        assert_eq!(probe.layout.get().unwrap().rect.w(), 368.0);
    }

    #[test]
    fn input_method_edits_the_drawn_line() {
        const ABSENT: Range16 = Range16 {
            location: NS_NOT_FOUND,
            length: 0,
        };
        let mark = |text: &str| InputRequest::SetMarked {
            text: text.to_owned(),
            selected: ABSENT,
            replacement: ABSENT,
        };
        let mut probe = Probe::new();
        assert!(probe.editor().is_none());
        snap(&probe, Size::new(400.0, 240.0).unwrap(), false);
        for request in [
            mark("ㅎ"),
            mark("하"),
            mark("한"),
            InputRequest::Insert {
                text: "한".to_owned(),
                replacement: ABSENT,
            },
            mark("ㄱ"),
        ] {
            let editor = probe.editor().unwrap();
            let (_, event) = Ime::handle(&editor, request, &Fixed).unwrap();
            assert!(probe.event(event.unwrap(), &Fixed).unwrap());
        }
        assert_eq!(probe.edit.text(), "한ㄱ");
        assert_eq!(probe.edit.marked(), Some(3..6));
        let caret = InputRequest::FirstRect(Range16 {
            location: 1,
            length: 0,
        });
        let (reply, _) = Ime::handle(&probe.editor().unwrap(), caret, &Fixed).unwrap();
        let InputReply::FirstRect { screen, .. } = reply else {
            panic!("caret")
        };
        assert_eq!((screen.origin.x, screen.origin.y), (24.0, 104.0));
        assert!(probe.event(Event::Focus(false), &Fixed).unwrap());
        assert!(probe.edit.marked().is_none());
        assert!(probe.editor().is_none());
    }
}
