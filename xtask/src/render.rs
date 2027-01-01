use crate::{ci, out};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const VIEWS: [&str; 8] = [
    "shell",
    "palette",
    "note",
    "edit",
    "search",
    "tasks",
    "organized",
    "agent",
];
const THEMES: [&str; 2] = ["light", "dark"];
const SIZES: [(u32, u32); 3] = [(960, 600), (1440, 900), (2560, 1440)];
const SCALES: [u32; 2] = [1, 2];

pub fn run(root: &Path) -> bool {
    if !ci::cargo(
        root,
        &["build", "--release", "--locked", "--package", "kestrel"],
    ) {
        return false;
    }
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        out::error(format_args!("render: the clock is before 1970"));
        return false;
    };
    let folder = format!(".shots/render-{}", now.as_secs());
    if let Err(error) =
        fs::create_dir_all(root.join(".shots")).and_then(|()| fs::create_dir(root.join(&folder)))
    {
        out::error(format_args!("render: {folder}: {error}"));
        return false;
    }
    let mut made = 0;
    for view in VIEWS {
        for theme in THEMES {
            for (w, h) in SIZES {
                for scale in SCALES {
                    let name = format!("{folder}/{view}-{theme}-{w}x{h}-{scale}x.png");
                    if !draw(root, &name, [view, theme], (w, h), scale) {
                        out::error(format_args!("render: {name} failed"));
                        return false;
                    }
                    made += 1;
                }
            }
        }
    }
    out::line(format_args!("render: {made} images in {folder}"));
    true
}

fn draw(root: &Path, name: &str, look: [&str; 2], (w, h): (u32, u32), scale: u32) -> bool {
    let [view, theme] = look;
    let file = root.join(name);
    let status = Command::new(root.join("target/release/kestrel"))
        .arg("--render")
        .arg(&file)
        .args(["--demo", "--view", view, "--theme", theme])
        .args(["--size", &format!("{w}x{h}"), "--scale", &scale.to_string()])
        .status();
    status.is_ok_and(|status| status.success())
        && fs::read(&file).is_ok_and(|png| dimensions(&png) == Some((w * scale, h * scale)))
}

fn dimensions(png: &[u8]) -> Option<(u32, u32)> {
    let header = png.strip_prefix(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?;
    let (width, rest) = header.split_first_chunk()?;
    let (height, _) = rest.split_first_chunk()?;
    Some((u32::from_be_bytes(*width), u32::from_be_bytes(*height)))
}

#[cfg(test)]
mod tests {
    use super::dimensions;

    #[test]
    fn only_a_png_header_has_dimensions() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x05\xa0\0\0\x03\x84\x08";
        assert_eq!(dimensions(png), Some((1440, 900)));
        assert_eq!(dimensions(&png[..23]), None);
        assert_eq!(dimensions(b"GIF89a"), None);
    }
}
