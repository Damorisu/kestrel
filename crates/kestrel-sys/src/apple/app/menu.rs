use super::{Application, Handler, get, main_thread, object_arg, query, required, set, state};
use crate::apple::{
    CfString, Id, Main, Owned, Raw,
    input::{Route, integer, take_press},
    message::*,
    pool,
    queue::callback,
};
use crate::{Error, Result};
use std::{collections::HashSet, ffi::CStr, marker::PhantomData, mem::transmute, ptr};

pub(in crate::apple) const COMMAND: usize = 1 << 20;
pub(in crate::apple) const KEY_MODIFIERS: usize = 0x1E_0000;
const MAX_ITEMS: usize = 256;
const MAX_TITLE_BYTES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    Quit,
    Hide,
    Minimize,
    Close,
    SelectAll(u16),
    Copy(u16),
    Cut(u16),
    Paste(u16),
    Command(u16),
}

impl MenuAction {
    const fn parts(self) -> (&'static CStr, Option<u16>) {
        match self {
            Self::Quit => (c"terminate:", None),
            Self::Hide => (c"hide:", None),
            Self::Minimize => (c"performMiniaturize:", None),
            Self::Close => (c"performClose:", None),
            Self::SelectAll(number) => (c"selectAll:", Some(number)),
            Self::Copy(number) => (c"copy:", Some(number)),
            Self::Cut(number) => (c"cut:", Some(number)),
            Self::Paste(number) => (c"paste:", Some(number)),
            Self::Command(number) => (c"kestrelCommand:", Some(number)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuItem<'a> {
    pub group: &'a str,
    pub title: &'a str,
    pub action: MenuAction,
    pub key: &'a str,
    pub modifiers: usize,
}

fn check(items: &[MenuItem<'_>]) -> Result<()> {
    if items.len() > MAX_ITEMS {
        return Err(Error::Limit("menu items"));
    }
    let mut numbers = HashSet::new();
    for item in items {
        for title in [item.group, item.title] {
            if title.is_empty() {
                return Err(Error::Invalid("menu title"));
            }
            if title.len() > MAX_TITLE_BYTES {
                return Err(Error::Limit("menu title"));
            }
        }
        let key = match item.key.as_bytes() {
            [] => true,
            [key] => {
                let known = matches!(key, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'\r');
                known && item.modifiers & COMMAND != 0
            }
            _ => false,
        };
        if !key || item.modifiers & !KEY_MODIFIERS != 0 {
            return Err(Error::Invalid("menu key"));
        }
        if let (_, Some(number)) = item.action.parts()
            && (number == 0 || !numbers.insert(number))
        {
            return Err(Error::Invalid("menu command"));
        }
    }
    Ok(())
}

fn set_mask(item: Id, mask: usize) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, usize);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(item, selector(c"setKeyEquivalentModifierMask:"), mask) }
}
fn set_tag(item: Id, tag: isize) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, isize);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(item, selector(c"setTag:"), tag) }
}
fn new_menu(title: &str) -> Result<Owned<()>> {
    let title = CfString::new(title)?;
    let allocated = required(get(class(c"NSMenu")?, c"alloc"))?;
    let menu = required(object_arg(allocated, c"initWithTitle:", title.as_ptr()))?;
    Ok(Owned(menu, PhantomData))
}
fn new_item(title: &str, action: Raw, key: &str) -> Result<Owned<()>> {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id, Raw, Id) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let (title, key) = (CfString::new(title)?, CfString::new(key)?);
    let allocated = required(get(class(c"NSMenuItem")?, c"alloc"))?;
    let raw = unsafe {
        send(
            allocated,
            selector(c"initWithTitle:action:keyEquivalent:"),
            title.as_ptr(),
            action,
            key.as_ptr(),
        )
    };
    Ok(Owned(required(raw)?, PhantomData))
}

impl Application {
    pub fn menu(&self, _: &Main, items: &[MenuItem<'_>]) -> Result<()> {
        check(items)?;
        pool(|_| {
            let mut groups = Vec::new();
            for item in items {
                if !groups.contains(&item.group) {
                    groups.push(item.group)
                }
            }
            let bar = new_menu("")?;
            for group in groups {
                let menu = new_menu(group)?;
                for item in items.iter().filter(|item| item.group == group) {
                    let (action, number) = item.action.parts();
                    let entry = new_item(item.title, selector(action).as_ptr(), item.key)?;
                    set_mask(entry.0, item.modifiers);
                    if let Some(number) = number {
                        set_tag(entry.0, number as isize)
                    }
                    set(menu.0, c"addItem:", entry.0.as_ptr())
                }
                let top = new_item(group, ptr::null_mut(), "")?;
                set(top.0, c"setSubmenu:", menu.0.as_ptr());
                set(bar.0, c"addItem:", top.0.as_ptr())
            }
            set(self.0.0, c"setMainMenu:", bar.0.as_ptr());
            Ok(())
        })
    }
}

fn numbered(this: Id, sender: Raw) -> Option<(Handler, u16)> {
    let item = Id::new(sender)?;
    if !query(item, c"isKindOfClass:", class(c"NSMenuItem").ok()?) {
        return None;
    }
    let number = u16::try_from(integer(item, c"tag")).ok()?;
    Some((unsafe { state::<Handler>(this) }?, number))
}
pub(super) extern "C" fn command(this: Id, _: Id, sender: Raw) {
    callback(|| {
        let main = main_thread();
        let by_hand = take_press(Route::Menu);
        if let Some((handler, number)) = numbered(this, sender) {
            handler.command(&main, number, by_hand)
        }
    })
}
pub(super) extern "C" fn validate(this: Id, _: Id, item: Raw) -> bool {
    callback(|| {
        let main = main_thread();
        numbered(this, item).is_some_and(|(handler, number)| handler.enabled(&main, number))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: MenuItem<'_> = MenuItem {
        group: "보기",
        title: "팔레트",
        action: MenuAction::Quit,
        key: "k",
        modifiers: COMMAND,
    };

    #[test]
    fn counts_and_titles_are_bounded() {
        assert_eq!(check(&[]), Ok(()));
        assert_eq!(check(&[ITEM; 256]), Ok(()));
        assert_eq!(check(&[ITEM; 257]), Err(Error::Limit("menu items")));
        let (fits, long) = ("a".repeat(256), "a".repeat(257));
        for (title, expected) in [
            ("", Err(Error::Invalid("menu title"))),
            (fits.as_str(), Ok(())),
            (long.as_str(), Err(Error::Limit("menu title"))),
        ] {
            assert_eq!(check(&[MenuItem { title, ..ITEM }]), expected);
            let group = title;
            assert_eq!(check(&[MenuItem { group, ..ITEM }]), expected);
        }
    }

    #[test]
    fn a_key_is_one_plain_letter_or_digit_with_command() {
        let shift = 1 << 17;
        for (key, modifiers, valid) in [
            ("k", COMMAND, true),
            ("1", COMMAND | shift, true),
            ("", 0, true),
            ("k", 0, false),
            ("k", shift, false),
            ("K", COMMAND | shift, false),
            ("kk", COMMAND, false),
            ("가", COMMAND, false),
            ("\u{1b}", COMMAND, false),
            ("k", COMMAND | (1 << 16), false),
            ("", 1 << 23, false),
        ] {
            let result = check(&[MenuItem {
                key,
                modifiers,
                ..ITEM
            }]);
            assert_eq!(result.is_ok(), valid, "{key:?} {modifiers:#x}");
        }
    }

    #[test]
    fn a_number_belongs_to_one_item() {
        let item = |action| MenuItem { action, ..ITEM };
        let (command, copy) = (MenuAction::Command(7), MenuAction::Copy(7));
        assert_eq!(check(&[item(command), item(MenuAction::Copy(8))]), Ok(()));
        assert_eq!(
            check(&[item(command), item(copy)]),
            Err(Error::Invalid("menu command"))
        );
        assert_eq!(check(&[ITEM, ITEM]), Ok(()));
    }

    #[test]
    fn the_default_tag_is_never_a_command() {
        let action = MenuAction::Command(0);
        assert_eq!(
            check(&[MenuItem { action, ..ITEM }]),
            Err(Error::Invalid("menu command"))
        );
    }
}
