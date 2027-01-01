use crate::{Error, Result, event::flags};
use kestrel_sys::apple::{MenuAction, MenuItem};
use kestrel_ui::Modifiers;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub id: u16,
    pub menu: &'static str,
    pub title: &'static str,
    pub key: &'static str,
    pub modifiers: Modifiers,
    pub enabled: bool,
}

impl Binding {
    pub const QUIT: u16 = u16::MAX;
    pub const HIDE: u16 = u16::MAX - 1;
    pub const MINIMIZE: u16 = u16::MAX - 2;
    pub const CLOSE: u16 = u16::MAX - 3;
    pub const SELECT_ALL: u16 = u16::MAX - 4;
    pub const COPY: u16 = u16::MAX - 5;
    pub const CUT: u16 = u16::MAX - 6;
    pub const PASTE: u16 = u16::MAX - 7;
    pub const OPEN_FOLDER: u16 = u16::MAX - 8;
    pub const OPEN_PROJECT: u16 = u16::MAX - 9;
    pub const CLONE_INTO: u16 = u16::MAX - 10;
    pub const ATTACH: u16 = u16::MAX - 11;

    const fn action(&self) -> MenuAction {
        match self.id {
            Self::QUIT => MenuAction::Quit,
            Self::HIDE => MenuAction::Hide,
            Self::MINIMIZE => MenuAction::Minimize,
            Self::CLOSE => MenuAction::Close,
            Self::SELECT_ALL => MenuAction::SelectAll(self.id),
            Self::COPY => MenuAction::Copy(self.id),
            Self::CUT => MenuAction::Cut(self.id),
            Self::PASTE => MenuAction::Paste(self.id),
            id => MenuAction::Command(id),
        }
    }
}

pub(crate) fn menu_items(bindings: &[Binding]) -> Result<Vec<MenuItem<'static>>> {
    let mut keys = HashSet::new();
    let item = |binding: &Binding| {
        if !binding.key.is_empty() && !keys.insert((binding.key, binding.modifiers)) {
            return Err(Error::Invalid("duplicate shortcut"));
        }
        Ok(MenuItem {
            group: binding.menu,
            title: binding.title,
            action: binding.action(),
            key: binding.key,
            modifiers: flags(binding.modifiers),
        })
    };
    bindings.iter().map(item).collect()
}
