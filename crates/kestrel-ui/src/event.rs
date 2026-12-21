use crate::{Edit, Error, Point, Result, text::is_hidden};
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

const MODIFIER_MASK: u8 = 0b0000_1111;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const COMMAND: Self = Self(1 << 0);
    pub const SHIFT: Self = Self(1 << 1);
    pub const OPTION: Self = Self(1 << 2);
    pub const CONTROL: Self = Self(1 << 3);

    pub fn from_bits(bits: u8) -> Result<Self> {
        if bits & !MODIFIER_MASK != 0 {
            return Err(Error::Invalid("modifiers"));
        }
        Ok(Self(bits))
    }

    pub const fn bits(self) -> u8 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn command(self) -> bool {
        self.0 & Self::COMMAND.0 != 0
    }

    pub const fn shift(self) -> bool {
        self.0 & Self::SHIFT.0 != 0
    }

    pub const fn option(self) -> bool {
        self.0 & Self::OPTION.0 != 0
    }

    pub const fn control(self) -> bool {
        self.0 & Self::CONTROL.0 != 0
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

impl BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

impl BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for Modifiers {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        self.intersection(rhs)
    }
}

impl BitAndAssign for Modifiers {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedKey {
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Named(NamedKey),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyState {
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyEvent {
    key: Key,
    state: KeyState,
    repeat: bool,
    modifiers: Modifiers,
}

impl KeyEvent {
    pub fn new(key: Key, state: KeyState, repeat: bool, modifiers: Modifiers) -> Result<Self> {
        if let Key::Char(ch) = key
            && is_hidden(ch)
        {
            return Err(Error::Invalid("key char"));
        }
        if state == KeyState::Up && repeat {
            return Err(Error::Invalid("key repeat"));
        }
        Ok(Self {
            key,
            state,
            repeat,
            modifiers,
        })
    }

    pub const fn key(self) -> Key {
        self.key
    }

    pub const fn state(self) -> KeyState {
        self.state
    }

    pub const fn repeat(self) -> bool {
        self.repeat
    }

    pub const fn modifiers(self) -> Modifiers {
        self.modifiers
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerKind {
    Down,
    Move,
    Drag,
    Up,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerEvent {
    kind: PointerKind,
    position: Point,
    button: Option<PointerButton>,
    clicks: u32,
}

impl PointerEvent {
    pub fn new(
        kind: PointerKind,
        position: Point,
        button: Option<PointerButton>,
        clicks: u32,
    ) -> Result<Self> {
        let valid = match kind {
            PointerKind::Down => button.is_some() && clicks >= 1,
            PointerKind::Drag | PointerKind::Up => button.is_some(),
            PointerKind::Move | PointerKind::Cancel => button.is_none() && clicks == 0,
        };
        if !valid {
            return Err(Error::Invalid("pointer"));
        }
        Ok(Self {
            kind,
            position,
            button,
            clicks,
        })
    }

    pub const fn kind(self) -> PointerKind {
        self.kind
    }

    pub const fn position(self) -> Point {
        self.position
    }

    pub const fn button(self) -> Option<PointerButton> {
        self.button
    }

    pub const fn clicks(self) -> u32 {
        self.clicks
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollUnit {
    Points,
    Lines,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScrollPhase {
    #[default]
    None,
    MayBegin,
    Began,
    Stationary,
    Changed,
    Ended,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelEvent {
    position: Point,
    dx: f64,
    dy: f64,
    unit: ScrollUnit,
    phase: ScrollPhase,
    momentum: ScrollPhase,
}

impl WheelEvent {
    pub fn new(
        position: Point,
        dx: f64,
        dy: f64,
        unit: ScrollUnit,
        phase: ScrollPhase,
        momentum: ScrollPhase,
    ) -> Result<Self> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(Error::Invalid("wheel delta"));
        }
        Ok(Self {
            position,
            dx,
            dy,
            unit,
            phase,
            momentum,
        })
    }

    pub const fn position(self) -> Point {
        self.position
    }

    pub const fn dx(self) -> f64 {
        self.dx
    }

    pub const fn dy(self) -> f64 {
        self.dy
    }

    pub const fn unit(self) -> ScrollUnit {
        self.unit
    }

    pub const fn phase(self) -> ScrollPhase {
        self.phase
    }

    pub const fn momentum(self) -> ScrollPhase {
        self.momentum
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Key(KeyEvent),
    Modifiers(Modifiers),
    Pointer(PointerEvent),
    Wheel(WheelEvent),
    Edit(Edit),
    Focus(bool),
    Command(u16),
}
