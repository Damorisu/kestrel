use crate::{
    Error, Links, MAX_NOTE_BYTES, Move, Vault, Watch, listing, path::clean_title, read_limited,
    scan, title_from, vault_name,
};
use kestrel_base::rng::Rng;
use kestrel_sys::fs::Dir;
use kestrel_text::hangul::to_nfc;
use std::{
    cmp::Ordering,
    ffi::OsStr,
    fs,
    io::{self, Read},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

struct Temp(PathBuf);
impl Temp {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kestrel-vault-unit-{label}-{:016x}",
            Rng::from_entropy().unwrap().next_u64()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn compare_names(a: &str, b: &str) -> Ordering {
    let ak = to_nfc(a).to_lowercase();
    let bk = to_nfc(b).to_lowercase();
    scan::natural_cmp(&ak, &bk).then_with(|| a.as_bytes().cmp(b.as_bytes()))
}

fn random_name(rng: &mut Rng) -> String {
    const PIECES: &[&str] = &[
        "0",
        "00",
        "01",
        "1",
        "2",
        "9",
        "10",
        "007",
        "999999999999999999999999",
        "1000000000000000000000000",
        "a",
        "A",
        "b",
        "B",
        "z",
        " ",
        "-",
        "_",
        ".",
        "가",
        "\u{1100}\u{1161}",
        "각",
        "\u{1100}\u{1161}\u{11A8}",
        "주차",
        "é",
        "İ",
        "i",
    ];
    let count = (rng.below(6) + 1) as usize;
    let mut s = String::new();
    for _ in 0..count {
        s.push_str(rng.pick(PIECES).unwrap());
    }
    s
}

#[test]
fn natural_order_antisymmetry_and_transitivity() {
    let mut rng = Rng::from_seed(0x5EED_CAFE_1234_5678);
    for _ in 0..10_000 {
        let a = random_name(&mut rng);
        let b = random_name(&mut rng);
        let c = random_name(&mut rng);
        assert_eq!(compare_names(&a, &a), Ordering::Equal);
        assert_eq!(compare_names(&a, &b), compare_names(&b, &a).reverse());
        assert_eq!(compare_names(&b, &c), compare_names(&c, &b).reverse());
        assert_eq!(compare_names(&a, &c), compare_names(&c, &a).reverse());

        let mut trio = [a, b, c];
        trio.sort_by(|x, y| compare_names(x, y));
        let ab = compare_names(&trio[0], &trio[1]);
        let bc = compare_names(&trio[1], &trio[2]);
        let ac = compare_names(&trio[0], &trio[2]);
        assert_ne!(ab, Ordering::Greater);
        assert_ne!(bc, Ordering::Greater);
        assert_ne!(ac, Ordering::Greater);
        if ab == Ordering::Less || bc == Ordering::Less {
            assert_eq!(ac, Ordering::Less);
        } else {
            assert_eq!(ac, Ordering::Equal);
        }
    }
}

#[test]
fn natural_order_examples() {
    let mut names = vec![
        "10주차",
        "2주차",
        "1주차",
        "01주차",
        "note 10",
        "note 2",
        "note",
        "Alpha",
        "alpha",
        "\u{1100}\u{1161}",
        "가",
    ];
    names.sort_by(|a, b| compare_names(a, b));
    assert_eq!(
        names,
        vec![
            "01주차",
            "1주차",
            "2주차",
            "10주차",
            "Alpha",
            "alpha",
            "note",
            "note 2",
            "note 10",
            "\u{1100}\u{1161}",
            "가",
        ]
    );
}

#[test]
fn vault_name_edge_cases() {
    assert_eq!(vault_name(Path::new("/")), "볼트");
    assert_eq!(vault_name(Path::new("/tmp/\u{1112}\u{1161}\u{11AB}")), "한");
    let invalid = Path::new(OsStr::from_bytes(b"/tmp/\xff\xfe"));
    assert_eq!(vault_name(invalid), "볼트");
}

struct GrowingReader {
    remaining: usize,
    read_total: usize,
}
impl Read for GrowingReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return Ok(0);
        }
        let n = buf.len().min(self.remaining).min(4096);
        buf[..n].fill(b'a');
        self.remaining -= n;
        self.read_total += n;
        Ok(n)
    }
}

#[test]
fn read_limited_caps_growing_stream() {
    let mut reader = GrowingReader {
        remaining: MAX_NOTE_BYTES * 4,
        read_total: 0,
    };
    let err = read_limited(&mut reader, 16).unwrap_err();
    assert!(matches!(err, Error::Limit("note bytes")));
    assert_eq!(reader.read_total, MAX_NOTE_BYTES + 1);
}

#[test]
fn scan_limits_entries_and_visited() {
    let tmp = Temp::new("limits");
    fs::create_dir(tmp.0.join("empty")).unwrap();
    fs::create_dir(tmp.0.join("sub")).unwrap();
    fs::write(tmp.0.join("sub/a.md"), "a").unwrap();
    fs::write(tmp.0.join("b.md"), "b").unwrap();
    fs::write(tmp.0.join(".hidden1"), "h").unwrap();
    fs::write(tmp.0.join(".hidden2"), "h").unwrap();
    let dir = Dir::open(&tmp.0).unwrap();

    let entries = scan::scan(&dir, 3, 100, 32).unwrap();
    assert_eq!(entries.len(), 3);
    assert!(matches!(
        scan::scan(&dir, 2, 100, 32),
        Err(Error::Limit("entries"))
    ));
    assert!(matches!(
        scan::scan(&dir, 100, 5, 32),
        Err(Error::Limit("visited"))
    ));
    assert_eq!(scan::scan(&dir, 100, 6, 32).unwrap().len(), 3);
}

#[test]
fn error_display_and_source() {
    use std::error::Error as _;

    for err in [
        Error::Limit("note bytes"),
        Error::Invalid("path"),
        Error::NotText,
        Error::Changed,
        Error::Missing,
        Error::ReadOnly,
    ] {
        assert!(!err.to_string().is_empty());
        assert!(err.source().is_none());
    }
    let io = Error::File(kestrel_base::Error::Io(io::Error::other("disk")));
    assert_eq!(io.to_string(), io.source().unwrap().to_string());
}

#[test]
fn any_text_becomes_a_title_that_can_be_created() {
    let mut texts: Vec<String> = [
        "",
        " ",
        "...",
        ". .a",
        "a/b:c#d^e[f]g|h\\i",
        "\u{202E}거꾸로\n둘째 줄",
        "\u{1112}\u{1161}\u{11AB}글",
    ]
    .map(str::to_owned)
    .into();
    texts.extend(["가", "a", "🙂", "\u{1112}\u{1161}"].map(|text| text.repeat(400)));
    let mut rng = Rng::from_seed(7);
    texts.extend((0..2000).map(|_| {
        let chars = (0..rng.next_u64() % 90).map(|_| {
            let bound = if rng.next_u64().is_multiple_of(2) {
                0x80
            } else {
                0x1_1000
            };
            char::from_u32((rng.next_u64() % bound) as u32).unwrap_or(' ')
        });
        chars.collect()
    }));
    for text in texts {
        for suffix in ["", " (충돌)"] {
            let title = title_from(&text, suffix);
            assert_eq!(clean_title(&title).unwrap(), title, "{text:?}");
            assert!(title.ends_with(suffix));
        }
    }
    assert_eq!(title_from("회의: 1/2", " (충돌)"), "회의  1 2 (충돌)");
}

#[test]
fn a_watch_never_reports_more_than_its_room() {
    let temp = Temp::new("room");
    let write = |name: &str, links: usize| {
        fs::write(temp.0.join(name), "[[가나다]]\n".repeat(links)).unwrap();
    };
    let one = crate::Meta::read("가.md", "[[가나다]]\n").size();
    for name in ["1.md", "2.md", "3.md"] {
        write(name, 4);
    }
    let mut watch = Watch::with_room(Vault::open(&temp.0).unwrap(), one * 10);
    let mut look = || {
        let mut sizes = Vec::new();
        let mut found = |path: &str, _: &str, meta: Option<crate::Meta>| {
            sizes.push((path.to_owned(), meta.map(|meta| meta.size() / one)));
            true
        };
        watch.look(&mut found).unwrap();
        sizes
    };
    let sized = |name: &str, size| (name.to_owned(), size);
    let first = [("1.md", Some(4)), ("2.md", Some(4)), ("3.md", None)];
    assert_eq!(look(), first.map(|(name, size)| sized(name, size)));
    write("1.md", 2);
    write("3.md", 5);
    assert_eq!(look(), [sized("1.md", Some(2)), sized("3.md", None)]);
    fs::remove_file(temp.0.join("2.md")).unwrap();
    write("3.md", 8);
    assert_eq!(look(), [sized("3.md", Some(8))]);
}

#[test]
fn a_note_changed_during_a_move_keeps_both_changes() {
    let temp = Temp::new("during");
    let file = temp.0.join("가.md");
    let first = "[[나]] 하나\n";
    fs::write(&file, first).unwrap();
    fs::write(temp.0.join("나.md"), "").unwrap();
    let vault = Vault::open(&temp.0).unwrap();
    let moved = Move {
        from: "나.md".to_owned(),
        to: "다.md".to_owned(),
    };
    let links = Links::new(&vault.scan().unwrap(), &moved, &|_| true);
    let planned = links.change("가.md", first).unwrap().unwrap();
    let cases = [
        (
            "[[나]] 하나 둘 [[나|셋]]\n",
            "[[다]] 하나 둘 [[다|셋]]\n",
            2,
        ),
        ("링크를 지운 글\n", "링크를 지운 글\n", 1),
    ];
    for (meanwhile, expected, links_after) in cases {
        let mut change = planned.clone();
        fs::write(&file, meanwhile).unwrap();
        vault.write_change(&links, &mut change).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), expected);
        assert_eq!(change.links, links_after);
    }
}

#[test]
fn a_listing_is_in_the_order_of_a_scan() {
    for seed in 0..120 {
        let mut rng = Rng::from_seed(seed);
        let temp = Temp::new("order");
        for _ in 0..14 {
            let mut path = temp.0.clone();
            for _ in 0..rng.below(3) {
                path.push(random_name(&mut rng).trim_start_matches('.'));
            }
            let name = random_name(&mut rng);
            let _ = fs::create_dir_all(&path);
            let _ = fs::write(
                path.join(format!("{}.md", name.trim_start_matches('.'))),
                "",
            );
        }
        let scanned = Vault::open(&temp.0).unwrap().scan().unwrap();
        let notes = scanned.iter().filter(|e| e.kind == crate::Kind::Note);
        let mut notes: Vec<&str> = notes.map(|entry| entry.path.as_str()).collect();
        notes.sort_by_cached_key(|_| rng.next_u64());
        assert_eq!(listing(notes), scanned, "{seed}");
    }
}

#[test]
fn picture_paths_are_confined() {
    let temp = Temp::new("pictures");
    let root = &temp.0;
    for dir in ["a", "b", ".hidden"] {
        fs::create_dir(root.join(dir)).unwrap()
    }
    for path in [
        "a/name.PNG",
        "b/name.png",
        "a/a b.JPG",
        ".hidden/name.png",
        "top.png",
        "a/top.png",
    ] {
        fs::write(root.join(path), path).unwrap()
    }
    std::os::unix::fs::symlink(root.join("top.png"), root.join("link.png")).unwrap();
    std::os::unix::fs::symlink(root.join("a"), root.join("alias")).unwrap();
    let vault = Vault::open(root).unwrap();
    assert!(vault.scan().unwrap().is_empty());
    let paths = vault.pictures().unwrap();
    let read = |target, wiki| vault.picture(&paths, "a/read.md", target, wiki);
    assert_eq!(read("name.png", true).unwrap(), b"a/name.PNG");
    assert_eq!(read("b/name.png", true).unwrap(), b"b/name.png");
    assert_eq!(read("top.png", true).unwrap(), b"top.png");
    assert_eq!(read("a%20b.jpg", false).unwrap(), b"a/a b.JPG");
    for found in ["../top.png", "./../top.png", "/top.png", "%2e%2e/top.png"] {
        assert_eq!(read(found, false).unwrap(), b"top.png", "{found}");
    }
    for bad in [
        "../../top.png",
        "../.hidden/name.png",
        ".hidden/name.png",
        "file:top.png",
        "https://x/name.png",
        "http:top.png",
        "missing.png",
        "link.png",
        "alias/name.png",
        "%2e%2e/%2e%2e/top.png",
    ] {
        for wiki in [false, true] {
            assert!(read(bad, wiki).is_err(), "{bad}")
        }
    }
    let file = fs::File::create(root.join("big.png")).unwrap();
    file.set_len(20_000_000).unwrap();
    assert_eq!(read("big.png", true).unwrap().len(), 20_000_000);
    file.set_len(20_000_001).unwrap();
    assert!(matches!(read("big.png", true), Err(Error::Limit(_))));
}
