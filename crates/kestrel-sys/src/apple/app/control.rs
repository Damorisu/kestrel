use super::{
    Application, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, Window, action, get, object_arg,
    required, set,
};
use crate::apple::{
    CfString, Id, Main, Point, Raw,
    cf::{CfRef, CfStringTag},
    input::unsigned,
    message::*,
    pool,
};
use crate::{Error, Result};
use std::{mem::transmute, ptr};

pub(in crate::apple) const ACTIVATION_POLICY_REGULAR: isize = 0;
pub(in crate::apple) const EVENT_TYPE_APPLICATION_DEFINED: usize = 15;
pub(in crate::apple) const FULL_SCREEN: usize = 1 << 14;
const MAX_TITLE_BYTES: usize = 256;
const MAX_FRAME_BYTES: usize = 256;

fn activation_policy(receiver: Id) -> isize {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> isize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"activationPolicy")) }
}

fn set_activation_policy(receiver: Id, policy: isize) -> bool {
    type Send = unsafe extern "C-unwind" fn(Id, Id, isize) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"setActivationPolicy:"), policy) }
}

fn activate_app(receiver: Id) {
    type Send = unsafe extern "C-unwind" fn(Id, Id);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"activate")) }
}

fn is_key_window(receiver: Id) -> bool {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"isKeyWindow")) }
}

fn application_event(cls: Id) -> Raw {
    type Send = unsafe extern "C-unwind" fn(
        Id,
        Id,
        usize,
        Point,
        usize,
        f64,
        isize,
        Raw,
        i16,
        isize,
        isize,
    ) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe {
        send(
            cls,
            selector(
                c"otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:",
            ),
            EVENT_TYPE_APPLICATION_DEFINED,
            Point::default(),
            0,
            0.0,
            0,
            ptr::null_mut(),
            0,
            0,
            0,
        )
    }
}

fn post_event(receiver: Id, event: Id, at_start: bool) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id, bool);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"postEvent:atStart:"), event, at_start) }
}

fn validate_title(title: &str) -> Result<&str> {
    if title.len() > MAX_TITLE_BYTES {
        return Err(Error::Limit("window title"));
    }
    Ok(title)
}

impl Application {
    pub fn regular(&self, _: &Main) -> Result<()> {
        pool(|_| {
            let app = self.0.0;
            if activation_policy(app) == ACTIVATION_POLICY_REGULAR {
                return Ok(());
            }
            if !set_activation_policy(app, ACTIVATION_POLICY_REGULAR) {
                return Err(Error::Framework("setActivationPolicy"));
            }
            Ok(())
        })
    }

    pub fn activate(&self, _: &Main) {
        pool(|_| activate_app(self.0.0))
    }

    pub fn appearance(&self, _: &Main, dark: Option<bool>) -> Result<()> {
        pool(|_| {
            let value = match dark {
                Some(true) => {
                    let name = unsafe { NSAppearanceNameDarkAqua };
                    required(object_arg(
                        class(c"NSAppearance")?,
                        c"appearanceNamed:",
                        name,
                    ))?
                    .as_ptr()
                }
                Some(false) => {
                    let name = unsafe { NSAppearanceNameAqua };
                    required(object_arg(
                        class(c"NSAppearance")?,
                        c"appearanceNamed:",
                        name,
                    ))?
                    .as_ptr()
                }
                None => ptr::null_mut(),
            };
            set(self.0.0, c"setAppearance:", value);
            Ok(())
        })
    }

    pub fn stop(&self, _: &Main) -> Result<()> {
        pool(|_| {
            let app = self.0.0;
            set(app, c"stop:", ptr::null_mut());
            let event = required(application_event(class(c"NSEvent")?))?;
            post_event(app, event, true);
            Ok(())
        })
    }
}

impl Window {
    pub fn title(&self, _: &Main, title: &str) -> Result<()> {
        let title = validate_title(title)?;
        pool(|_| {
            let value = CfString::new(title)?;
            set(self.window.0, c"setTitle:", value.as_ptr().as_ptr());
            Ok(())
        })
    }

    pub fn is_key(&self, _: &Main) -> bool {
        pool(|_| is_key_window(self.window.0))
    }

    pub fn center(&self, _: &Main) {
        pool(|_| action(self.window.0, c"center"))
    }

    pub fn saved_frame(&self, _: &Main) -> Result<Option<String>> {
        pool(|_| {
            if unsigned(self.window.0, c"styleMask") & FULL_SCREEN != 0 {
                return Ok(None);
            }
            let raw = get(self.window.0, c"stringWithSavedFrame");
            let text = unsafe { CfRef::<CfStringTag>::from_get(raw, "stringWithSavedFrame") }?;
            text.to_utf8(MAX_FRAME_BYTES).map(Some)
        })
    }

    pub fn restore_frame(&self, _: &Main, frame: &str) -> Result<()> {
        if frame.len() > MAX_FRAME_BYTES {
            return Err(Error::Limit("window frame"));
        }
        pool(|_| {
            let frame = CfString::new(frame)?;
            set(
                self.window.0,
                c"setFrameFromString:",
                frame.as_ptr().as_ptr(),
            );
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_length_boundary_allows_256_and_rejects_257_bytes() {
        assert_eq!(validate_title(""), Ok(""));
        assert_eq!(validate_title("Kestrel"), Ok("Kestrel"));

        let exact_ascii = "a".repeat(MAX_TITLE_BYTES);
        assert_eq!(validate_title(&exact_ascii), Ok(exact_ascii.as_str()));

        let over_ascii = "a".repeat(MAX_TITLE_BYTES + 1);
        assert_eq!(
            validate_title(&over_ascii),
            Err(Error::Limit("window title"))
        );

        let exact_utf8 = format!("{}a", "가".repeat(85));
        assert_eq!(exact_utf8.len(), MAX_TITLE_BYTES);
        assert_eq!(validate_title(&exact_utf8), Ok(exact_utf8.as_str()));

        let over_utf8 = format!("{}ab", "가".repeat(85));
        assert_eq!(over_utf8.len(), MAX_TITLE_BYTES + 1);
        assert_eq!(
            validate_title(&over_utf8),
            Err(Error::Limit("window title"))
        );
    }
}
