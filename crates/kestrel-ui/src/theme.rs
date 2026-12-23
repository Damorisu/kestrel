use crate::Rgba;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Background,
    Panel,
    Bar,
    Track,
    Selection,
    Text,
    Muted,
    Focus,
    KeyBackground,
    KeyText,
    Warning,
    Danger,
    Provider1,
    Provider2,
    Provider3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    mode: Mode,
}

impl Theme {
    pub const fn new(mode: Mode) -> Self {
        Self { mode }
    }

    pub const fn color(&self, role: Role) -> Rgba {
        let (light, dark) = match role {
            Role::Background => (0xFFFFFF, 0x0B0B0B),
            Role::Panel => (0xF5F5F5, 0x242424),
            Role::Bar => (0xEEEEEE, 0x262626),
            Role::Track => (0xDDDDDD, 0x303030),
            Role::Selection => (0xDBEAFE, 0x363636),
            Role::Text => (0x0B0B0B, 0xF5F5F5),
            Role::Muted => (0x474747, 0x9C9C9C),
            Role::Focus => (0x0F4A96, 0x519CED),
            Role::KeyBackground => (0x474747, 0x9C9C9C),
            Role::KeyText => (0xFFFFFF, 0x0B0B0B),
            Role::Warning => (0xFBB315, 0xFBB315),
            Role::Danger => (0xDC3C3D, 0xDC3C3D),
            Role::Provider1 => (0xE76624, 0xE76624),
            Role::Provider2 => (0x338CED, 0x338CED),
            Role::Provider3 => (0x00A888, 0x00A888),
        };
        rgb(match self.mode {
            Mode::Light => light,
            Mode::Dark => dark,
        })
    }

    pub const fn shade(&self) -> Rgba {
        let alpha = match self.mode {
            Mode::Light => 0x40,
            Mode::Dark => 0x99,
        };
        Rgba::new(0, 0, 0, alpha)
    }
}

const fn rgb(hex: u32) -> Rgba {
    let [_, r, g, b] = hex.to_be_bytes();
    Rgba::rgb(r, g, b)
}

pub fn contrast(a: Rgba, b: Rgba) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn luminance(color: Rgba) -> f64 {
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
