use crate::{files, out};
use std::fs::{self, OpenOptions};
use std::io::{self, Error, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

const DATA: &str = "tests/data/unicode-18.0.0";
const TABLE: &str = "crates/kestrel-text/src/tables.rs";

#[derive(Clone, Copy)]
enum Kind {
    Gcb,
    Wb,
    Incb,
    Pict,
}

impl Kind {
    fn variant(self, raw: &str) -> io::Result<&str> {
        use Kind::*;
        Ok(match (self, raw) {
            (Gcb | Wb, "CR") => "Cr",
            (Gcb | Wb, "LF") => "Lf",
            (Gcb | Wb, "ZWJ") => "Zwj",
            (Gcb | Wb, "Regional_Indicator") => "RegionalIndicator",
            (Gcb, "LV") => "Lv",
            (Gcb, "LVT") => "Lvt",
            (Wb, "Hebrew_Letter") => "HebrewLetter",
            (Wb, "Single_Quote") => "SingleQuote",
            (Wb, "Double_Quote") => "DoubleQuote",
            (Gcb | Wb, "Other")
            | (Gcb | Wb | Incb, "Extend")
            | (Gcb, "Control" | "Prepend" | "SpacingMark" | "L" | "V" | "T")
            | (
                Wb,
                "Newline" | "Format" | "Katakana" | "ALetter" | "MidNumLet" | "MidLetter"
                | "MidNum" | "Numeric" | "ExtendNumLet" | "WSegSpace",
            )
            | (Incb, "None" | "Linker" | "Consonant") => raw,
            (Pict, "Extended_Pictographic") => "",
            _ => return Err(Error::other("unknown property value")),
        })
    }
}

fn point(s: &str) -> io::Result<u32> {
    if s.bytes().all(|b| b.is_ascii_hexdigit())
        && let Ok(n @ 0..=0x10ffff) = u32::from_str_radix(s, 16)
    {
        return Ok(n);
    }
    Err(Error::other("invalid code point"))
}

type Row<'a> = (u32, u32, &'a str);

fn ranges(kind: Kind, input: &str) -> io::Result<Vec<Row<'_>>> {
    let mut rows = Vec::new();
    for line in input.lines() {
        let line = line.split_once('#').map_or(line, |p| p.0).trim();
        if line.is_empty() {
            continue;
        }
        let (span, value) = line
            .split_once(';')
            .ok_or_else(|| Error::other("missing property"))?;
        let value = match kind {
            Kind::Incb => {
                let (name, rest) = value.split_once(';').unwrap_or((value, ""));
                if name.trim() != "InCB" {
                    continue;
                }
                rest.trim()
            }
            Kind::Pict if value.trim() != "Extended_Pictographic" => continue,
            _ => value.trim(),
        };
        let (a, b) = span.split_once("..").unwrap_or((span, span));
        let (start, end) = (point(a.trim())?, point(b.trim())?);
        if start > end {
            return Err(Error::other("reversed range"));
        }
        rows.push((start, end, kind.variant(value)?));
    }
    rows.sort_unstable_by_key(|row| row.0);
    let mut merged: Vec<Row<'_>> = Vec::new();
    for (start, end, value) in rows {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                return Err(Error::other("overlapping ranges"));
            }
            if start == last.1 + 1 && value == last.2 {
                last.1 = end;
                continue;
            }
        }
        merged.push((start, end, value));
    }
    Ok(merged)
}

fn read(root: &Path, name: &str) -> io::Result<String> {
    String::from_utf8(files::bytes(root, &Path::new(DATA).join(name))?).map_err(Error::other)
}

fn generate(root: &Path) -> io::Result<(String, String)> {
    let mut code = String::from(
        "use crate::props::{Gcb, Incb, Wb};\n\npub(crate) const UNICODE_VERSION: (u8, u8, u8) = (18, 0, 0);\n",
    );
    let mut summary = String::from("gen-unicode: ");
    for (kind, name, ty, file) in [
        (Kind::Gcb, "GCB", "Gcb", "GraphemeBreakProperty.txt"),
        (Kind::Wb, "WB", "Wb", "WordBreakProperty.txt"),
        (Kind::Incb, "INCB", "Incb", "DerivedCoreProperties-1.txt"),
        (Kind::Pict, "EXT_PICT", "", "emoji-data.txt"),
    ] {
        let mut input = read(root, file)?;
        if matches!(kind, Kind::Incb) {
            input.push_str(&read(root, "DerivedCoreProperties-2.txt")?)
        }
        let rows = ranges(kind, &input)?;
        let n = rows.len();
        let field = if ty.is_empty() {
            summary.push_str(&format!("extpict {n} ranges"));
            String::new()
        } else {
            summary.push_str(&format!("{} {n}, ", ty.to_ascii_lowercase()));
            format!(", {ty}")
        };
        code.push_str(&format!(
            "\n#[rustfmt::skip]\npub(crate) static {name}: [(u32, u32{field}); {n}] = [\n"
        ));
        for (start, end, value) in rows {
            let variant = if ty.is_empty() {
                String::new()
            } else {
                format!(", {ty}::{value}")
            };
            code.push_str(&format!("    (0x{start:04X}, 0x{end:04X}{variant}),\n"));
        }
        code.push_str("];\n");
        if code.len() > 1024 * 1024 {
            return Err(Error::other("table too large"));
        }
    }
    Ok((code, summary))
}

fn replace(root: &Path, code: &str) -> io::Result<()> {
    let target = root.join(TABLE);
    let temp = target.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(files::MACOS_O_NOFOLLOW_ANY)
        .open(&temp)?;
    let result = file
        .write_all(code.as_bytes())
        .and_then(|_| fs::rename(&temp, target));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn execute(root: &Path, check: bool) -> io::Result<String> {
    let (code, summary) = generate(root)?;
    match files::bytes(root, Path::new(TABLE)) {
        Ok(bytes) if check && bytes != code.as_bytes() => {
            return Err(Error::other(format!("{TABLE} is stale")));
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound && !check => {}
        Err(e) => return Err(e),
    }
    if !check {
        replace(root, &code)?
    }
    Ok(summary)
}

pub fn check(root: &Path) -> bool {
    run(root, true)
}

pub fn run(root: &Path, check: bool) -> bool {
    match execute(root, check) {
        Ok(summary) => {
            out::line(summary);
            true
        }
        Err(e) => {
            out::error(format!("gen-unicode: {e}"));
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_counts() {
        let root = crate::repo_root().unwrap();
        assert_eq!(
            generate(&root).unwrap().1,
            "gen-unicode: gcb 1392, wb 1114, incb 483, extpict 156 ranges"
        );
    }

    #[test]
    fn invalid_ranges() {
        for input in [
            "41..43; L\n43; L",
            "41; Unknown",
            "GG; L",
            "+1; L",
            "110000; L",
            "42..41; L",
        ] {
            assert!(ranges(Kind::Gcb, input).is_err(), "{input}");
        }
        assert!(ranges(Kind::Incb, "41; InCB; Invalid").is_err());
        assert!(ranges(Kind::Wb, "41; Prepend").is_err());
    }

    #[test]
    fn merges_sorted_neighbors() {
        assert_eq!(
            ranges(Kind::Gcb, "43; T\n42; L # note\n41; L\n45; T").unwrap(),
            [(65, 66, "L"), (67, 67, "T"), (69, 69, "T")]
        );
    }

    struct CopyRoot(std::path::PathBuf);
    impl Drop for CopyRoot {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn check_detects_stale_copies() {
        let source = crate::repo_root().unwrap();
        assert!(check(&source));
        let path = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kestrel-unicode-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let copy = CopyRoot(path);
        let root = &copy.0;
        let table = root.join(TABLE);
        fs::create_dir_all(table.parent().unwrap()).unwrap();
        fs::create_dir_all(root.join(DATA)).unwrap();
        for name in [
            "GraphemeBreakProperty.txt",
            "WordBreakProperty.txt",
            "DerivedCoreProperties-1.txt",
            "DerivedCoreProperties-2.txt",
            "emoji-data.txt",
        ] {
            fs::write(root.join(DATA).join(name), read(&source, name).unwrap()).unwrap();
        }
        let original = files::bytes(&source, Path::new(TABLE)).unwrap();
        assert!(execute(root, true).is_err());
        let temp = table.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temp, "reserved").unwrap();
        assert!(execute(root, false).is_err());
        assert_eq!(fs::read(&temp).unwrap(), b"reserved");
        fs::remove_file(temp).unwrap();
        execute(root, false).unwrap();
        assert_eq!(fs::read(&table).unwrap(), original);
        assert!(check(root));
        let changed =
            String::from_utf8(original.clone())
                .unwrap()
                .replacen("Gcb::Control", "Gcb::Other", 1);
        fs::write(&table, &changed).unwrap();
        assert!(!check(root));
        assert_eq!(fs::read(&table).unwrap(), changed.as_bytes());
        execute(root, false).unwrap();
        let name = "GraphemeBreakProperty.txt";
        let data = read(root, name)
            .unwrap()
            .replacen("; Prepend", "; Extend", 1);
        fs::write(root.join(DATA).join(name), data).unwrap();
        assert_eq!(
            execute(root, true).unwrap_err().to_string(),
            format!("{TABLE} is stale")
        );
        assert_eq!(fs::read(&table).unwrap(), original);
        fs::remove_file(&table).unwrap();
        std::os::unix::fs::symlink(name, &table).unwrap();
        assert!(execute(root, false).is_err());
        assert!(table.is_symlink());
        let input = root.join(DATA).join(name);
        let real = input.with_extension("orig");
        fs::rename(&input, &real).unwrap();
        std::os::unix::fs::symlink(&real, &input).unwrap();
        assert!(generate(root).is_err());
        fs::remove_file(&input).unwrap();
        fs::write(&input, [0xff]).unwrap();
        assert!(generate(root).is_err());
        fs::write(&input, vec![b' '; 1024 * 1024 + 1]).unwrap();
        assert!(generate(root).is_err());
    }

    #[test]
    fn mixed_properties() {
        assert_eq!(
            ranges(Kind::Incb, "\n# x\nGG; Other\n0000a..B; InCB; Extend").unwrap(),
            [(10, 11, "Extend")]
        );
        assert_eq!(
            ranges(Kind::Pict, "GG; Emoji\n10FFFF; Extended_Pictographic").unwrap(),
            [(0x10ffff, 0x10ffff, "")]
        );
        assert!(ranges(Kind::Pict, "41").is_err());
    }

    #[test]
    fn empty_tables_count_toward_size_limit() {
        let path = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kestrel-size-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let copy = CopyRoot(path);
        let data = copy.0.join(DATA);
        fs::create_dir_all(&data).unwrap();
        for name in [
            "WordBreakProperty.txt",
            "DerivedCoreProperties-1.txt",
            "DerivedCoreProperties-2.txt",
            "emoji-data.txt",
        ] {
            fs::write(data.join(name), "").unwrap();
        }
        let file = data.join("GraphemeBreakProperty.txt");
        let mut input = String::new();
        for i in 0..32750 {
            input.push_str(&format!("{:X}; L\n", 0x10000 + 2 * i));
        }
        fs::write(&file, &input).unwrap();
        let remaining = 1024 * 1024 - generate(&copy.0).unwrap().0.len();
        for i in 0..=remaining / 32 {
            input.push_str(&format!("{:X}; L\n", 0x30000 + 2 * i));
        }
        fs::write(file, input).unwrap();
        assert_eq!(
            generate(&copy.0).unwrap_err().to_string(),
            "table too large"
        );
    }
}
