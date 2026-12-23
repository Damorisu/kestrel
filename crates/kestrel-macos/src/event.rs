use crate::{Error, Result};
use kestrel_sys::apple::{ButtonAction, NativeEvent};
use kestrel_ui::{
    Event, Key, KeyEvent, KeyState, Modifiers, NamedKey as N, Point, PointerButton, PointerEvent,
    PointerKind, ScrollPhase, ScrollUnit, WheelEvent,
};
use std::ops::RangeInclusive;

const FUNCTION_KEYS: RangeInclusive<char> = '\u{f700}'..='\u{f8ff}';

const MODIFIER_FLAGS: [(usize, Modifiers); 4] = [
    (1 << 17, Modifiers::SHIFT),
    (1 << 18, Modifiers::CONTROL),
    (1 << 19, Modifiers::OPTION),
    (1 << 20, Modifiers::COMMAND),
];

pub(crate) fn modifiers(flags: usize) -> Modifiers {
    let mut result = Modifiers::NONE;
    for (flag, value) in MODIFIER_FLAGS {
        if flags & flag != 0 {
            result |= value;
        }
    }
    result
}

pub(crate) fn flags(modifiers: Modifiers) -> usize {
    let held = MODIFIER_FLAGS
        .iter()
        .filter(|(_, m)| modifiers.contains(*m));
    held.map(|(flag, _)| flag).sum()
}

fn phase(raw: usize) -> Option<ScrollPhase> {
    Some(match raw {
        0 => ScrollPhase::None,
        1 => ScrollPhase::Began,
        2 => ScrollPhase::Stationary,
        4 => ScrollPhase::Changed,
        8 => ScrollPhase::Ended,
        16 => ScrollPhase::Cancelled,
        32 => ScrollPhase::MayBegin,
        _ => return None,
    })
}

fn character(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let ch = chars.next()?;
    let plain = !ch.is_control() && !FUNCTION_KEYS.contains(&ch);
    (plain && chars.next().is_none()).then_some(ch.to_ascii_lowercase())
}

pub fn translate(native: NativeEvent) -> Result<Option<Event>> {
    Ok(Some(match native {
        NativeEvent::Focus(active) => Event::Focus(active),
        NativeEvent::FlagsChanged {
            modifiers: flags, ..
        } => Event::Modifiers(modifiers(flags)),
        NativeEvent::Key {
            down,
            code,
            characters,
            unmodified,
            repeat,
            modifiers: flags,
        } => {
            let mods = modifiers(flags);
            let state = if down { KeyState::Down } else { KeyState::Up };
            let key = match code {
                36 | 76 => Key::Named(N::Enter),
                53 => Key::Named(N::Escape),
                48 => Key::Named(N::Tab),
                51 => Key::Named(N::Backspace),
                117 => Key::Named(N::Delete),
                123 => Key::Named(N::Left),
                124 => Key::Named(N::Right),
                125 => Key::Named(N::Down),
                126 => Key::Named(N::Up),
                115 => Key::Named(N::Home),
                119 => Key::Named(N::End),
                116 => Key::Named(N::PageUp),
                121 => Key::Named(N::PageDown),
                _ => {
                    let latin = mods.command() && matches!(characters.as_bytes(), [b' '..=b'~']);
                    let Some(ch) = character(if latin { &characters } else { &unmodified }) else {
                        return Ok(None);
                    };
                    Key::Char(ch)
                }
            };
            Event::Key(KeyEvent::new(key, state, repeat, mods)?)
        }
        NativeEvent::Button {
            action,
            position,
            button,
            clicks,
            ..
        } => {
            let button = match button {
                0 => PointerButton::Left,
                1 => PointerButton::Right,
                2 => PointerButton::Middle,
                _ => return Ok(None),
            };
            let kind = match action {
                ButtonAction::Down => PointerKind::Down,
                ButtonAction::Up => PointerKind::Up,
                ButtonAction::Drag => PointerKind::Drag,
            };
            Event::Pointer(PointerEvent::new(
                kind,
                Point::new(position.x, position.y)?,
                Some(button),
                u32::try_from(clicks).map_err(|_| Error::Invalid("click count"))?,
            )?)
        }
        NativeEvent::Scroll {
            position,
            dx,
            dy,
            precise,
            phase: contact,
            momentum,
            ..
        } => {
            let (Some(contact), Some(momentum)) = (phase(contact), phase(momentum)) else {
                return Ok(None);
            };
            Event::Wheel(WheelEvent::new(
                Point::new(position.x, position.y)?,
                dx,
                dy,
                if precise {
                    ScrollUnit::Points
                } else {
                    ScrollUnit::Lines
                },
                contact,
                momentum,
            )?)
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_sys::apple::Point as Position;
    #[test]
    fn buttons_flags_and_wheels() -> Result<()> {
        let position = Position { x: -8., y: 1. };
        let button = |button, clicks| {
            translate(NativeEvent::Button {
                action: ButtonAction::Down,
                position,
                button,
                clicks,
                modifiers: 0,
            })
        };
        for (i, b) in [
            (0, PointerButton::Left),
            (1, PointerButton::Right),
            (2, PointerButton::Middle),
        ] {
            assert_eq!(
                button(i, 3)?,
                Some(Event::Pointer(PointerEvent::new(
                    PointerKind::Down,
                    Point::new(-8., 1.)?,
                    Some(b),
                    3
                )?))
            );
        }
        assert!(button(3, 1)?.is_none());
        assert!(button(0, 0).is_err());
        assert!(button(0, isize::MAX).is_err());
        for (bit, m) in [
            (17, Modifiers::SHIFT),
            (18, Modifiers::CONTROL),
            (19, Modifiers::OPTION),
            (20, Modifiers::COMMAND),
        ] {
            assert_eq!(
                translate(NativeEvent::FlagsChanged {
                    code: 0,
                    modifiers: (1 << bit) | 0xa10000
                })?,
                Some(Event::Modifiers(m))
            );
        }
        let wheel = |dy, precise, phase| {
            translate(NativeEvent::Scroll {
                position,
                dx: -1.,
                dy,
                precise,
                phase,
                momentum: 8,
                modifiers: 0,
            })
        };
        for (dy, precise, unit) in [
            (1., false, ScrollUnit::Lines),
            (0.5, true, ScrollUnit::Points),
        ] {
            assert_eq!(
                wheel(dy, precise, 4)?,
                Some(Event::Wheel(WheelEvent::new(
                    Point::new(-8., 1.)?,
                    -1.,
                    dy,
                    unit,
                    ScrollPhase::Changed,
                    ScrollPhase::Ended
                )?))
            );
        }
        assert!(wheel(f64::NAN, true, 4).is_err());
        assert!(wheel(1., true, 99)?.is_none());
        Ok(())
    }
    #[test]
    fn latin_command_and_named_keys() -> Result<()> {
        let key = |code, characters: &str, unmodified: &str| {
            translate(NativeEvent::Key {
                down: true,
                code,
                characters: characters.into(),
                unmodified: unmodified.into(),
                repeat: false,
                modifiers: 0x120000,
            })
        };
        for (code, n) in [
            (36, N::Enter),
            (76, N::Enter),
            (53, N::Escape),
            (48, N::Tab),
            (51, N::Backspace),
            (117, N::Delete),
            (123, N::Left),
            (124, N::Right),
            (125, N::Down),
            (126, N::Up),
            (115, N::Home),
            (119, N::End),
            (116, N::PageUp),
            (121, N::PageDown),
        ] {
            assert!(matches!(key(code,"","")?,Some(Event::Key(k)) if k.key()==Key::Named(n)));
        }
        assert_eq!(
            key(0, "A", "ㅁ")?,
            Some(Event::Key(KeyEvent::new(
                Key::Char('a'),
                KeyState::Down,
                false,
                Modifiers::COMMAND | Modifiers::SHIFT
            )?))
        );
        assert!(key(0, "", "ab")?.is_none());
        assert!(key(0, "", "\n")?.is_none());
        for value in ["\u{f700}", "\u{f704}", "\u{f8ff}"] {
            assert!(key(122, "", value)?.is_none());
        }
        Ok(())
    }
}
