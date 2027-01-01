#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use kestrel_base::{rng::Rng, speed::is_within};
use kestrel_vault::{
    Entry, Index, Kind, MAX_INDEXED_NOTE_BYTES, MAX_LISTED_TAGS, Meta, Vault, Watch, local,
};
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let name = format!(
            "kestrel-index-test-{:016x}",
            Rng::from_entropy().unwrap().next_u64()
        );
        let path = std::env::temp_dir().canonicalize().unwrap().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn vault(&self) -> Vault {
        Vault::open(&self.0).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const NOTES: [(&str, &str); 8] = [
    (
        "회의/첫 모임.md",
        "---
tags: [회의, 계획/올해]
상태: 진행
날짜: 2026-12-23
관련: \"[[자료]]\"
참석: [가람, 나래]
---
# 모임

[[자료]]와 [[자료|참고]]를 본다. [[회의/자료]]도 본다.

- [[빈 이름]] #계획
- [규칙](../규칙.md#둘째), ![[그림 노트#^a1]], [바깥](https://example.com/자료.md)
",
    ),
    (
        "회의/자료.md",
        "# 자료\n\n[위](../%EC%9E%90%EB%A3%8C.md) [[#자료]] [여기](#자료) [[회의/자료]]\n\n`[[규칙]]` #회의\n",
    ),
    (
        "자료.md",
        "---\n상태: 끝\n참석: 나래\n---\n[옆](회의/자료.md) [밖](../규칙.md)\n",
    ),
    (
        "규칙.md",
        "이 줄은 앞 글이 아주 길게 이어지는 줄에서도 링크 [[첫 모임]] 앞뒤만 남긴다. 뒤에 남는 글은 여기까지다.\n#계획/내년\n",
    ),
    (
        "그림 노트.md",
        "| 표 | 칸 |\n|---|---|\n| [[자료\\|별칭]] | [[RULE]] |\n\n그림 ^a1\n",
    ),
    (
        "폴더/하위/노트.md",
        "---\ntags: 회의, #계획 2026\n상태: \"진행\"\n끝남: true\n---\n[[노트]] [[하위/노트]]\n",
    ),
    (
        "폴더/Rule.md",
        "[[첫 모임]]\n\n[[첫 모임]] 그리고 [[첫 모임#모임]]\n",
    ),
    ("폴더/빈 글.md", ""),
];

fn sample() -> (Temp, Index) {
    let folder = Temp::new();
    for (path, text) in NOTES {
        folder.write(path, text);
    }
    let vault = folder.vault();
    let mut index = Index::default();
    assert!(index.list(vault.scan().unwrap()));
    let look = |path: &str, _: &str, meta| {
        index.put(path, meta);
        true
    };
    assert!(Watch::new(vault).look(&mut { look }).unwrap());
    (folder, index)
}

fn paths(entries: &[&Entry]) -> Vec<String> {
    entries.iter().map(|entry| entry.path.clone()).collect()
}

#[test]
fn names_lead_to_the_expected_notes() {
    let (_folder, index) = sample();
    let named = |name: &str| index.named(name).map(|entry| entry.path.as_str());
    for (name, expected) in [
        ("자료", Some("자료.md")),
        ("회의/자료", Some("회의/자료.md")),
        ("회의/자료.MD", Some("회의/자료.md")),
        ("/회의/자료", Some("회의/자료.md")),
        ("첫 모임", Some("회의/첫 모임.md")),
        (
            "\u{110E}\u{1165}\u{11BA} \u{1106}\u{1169}\u{110B}\u{1175}\u{11B7}",
            Some("회의/첫 모임.md"),
        ),
        ("rule", Some("폴더/Rule.md")),
        ("노트", Some("폴더/하위/노트.md")),
        ("하위/노트", None),
        ("폴더", None),
        ("빈 이름", None),
        ("", None),
    ] {
        assert_eq!(named(name), expected, "{name:?}");
    }
    let placed = |path: &str| index.placed(path).map(|entry| entry.path.as_str());
    assert_eq!(placed("회의/자료.md"), Some("회의/자료.md"));
    assert_eq!(placed("첫 모임.md"), None);
}

#[test]
fn addresses_inside_the_vault_become_paths() {
    let from = "회의/첫 모임.md";
    for (address, expected) in [
        ("../규칙.md#둘째", Some(("규칙.md", "둘째"))),
        ("자료.md", Some(("회의/자료.md", ""))),
        ("./하위//자료.md", Some(("회의/하위/자료.md", ""))),
        ("/자료.md", Some(("자료.md", ""))),
        (
            "%EC%9E%90%EB%A3%8C.MD#%EB%81%9D",
            Some(("회의/자료.MD", "끝")),
        ),
        ("#제목", Some((from, "제목"))),
        ("", Some((from, ""))),
        ("../../밖.md", None),
        ("https://example.com/자료.md", None),
        ("file:/자료.md", None),
        ("그림.png", None),
        ("자료", None),
        ("자료%2.md", None),
        ("자료%GG.md", None),
        ("%FF.md", None),
    ] {
        let expected = expected.map(|(path, place)| (path.to_owned(), place.to_owned()));
        assert_eq!(local(from, address), expected, "{address:?}");
    }
}

#[test]
fn every_link_to_a_note_is_listed_once_a_line() {
    let (_folder, index) = sample();
    let links = |path: &str| -> Vec<String> {
        let found = index.links_to(path).into_iter();
        let lines = found.flat_map(|(entry, links)| {
            let path = entry.path.clone();
            links.into_iter().map(move |link| {
                let at = NOTES.iter().find(|(name, _)| *name == path).unwrap().1;
                assert!(at[link.at..].starts_with(['[', '!']), "{link:?}");
                format!("{path} | {}", link.text)
            })
        });
        lines.collect()
    };
    let expected: [(&str, &[&str]); 8] = [
        (
            "자료.md",
            &[
                "회의/자료.md | [위](../%EC%9E%90%EB%A3%8C.md) [[#자료]] [여기](#자료) [[회의/자료]]",
                "회의/첫 모임.md | 관련: \"[[자료]]\"",
                "회의/첫 모임.md | [[자료]]와 [[자료|참고]]를 본다. [[회의/자료]]도 본다.",
                "그림 노트.md | | [[자료\\|별칭]] | [[RULE]] |",
            ],
        ),
        (
            "회의/자료.md",
            &[
                "회의/첫 모임.md | …[[자료|참고]]를 본다. [[회의/자료]]도 본다.",
                "자료.md | [옆](회의/자료.md) [밖](../규칙.md)",
            ],
        ),
        (
            "회의/첫 모임.md",
            &[
                "폴더/Rule.md | [[첫 모임]]",
                "폴더/Rule.md | [[첫 모임]] 그리고 [[첫 모임#모임]]",
                "규칙.md | …이어지는 줄에서도 링크 [[첫 모임]] 앞뒤만 남긴다. 뒤에 남는 글은 여기까지다.",
            ],
        ),
        (
            "규칙.md",
            &[
                "회의/첫 모임.md | - [규칙](../규칙.md#둘째), ![[그림 노트#^a1]], [바깥](https://example.com/자료.md)",
            ],
        ),
        (
            "그림 노트.md",
            &[
                "회의/첫 모임.md | - [규칙](../규칙.md#둘째), ![[그림 노트#^a1]], [바깥](https://example.com/자료.md)",
            ],
        ),
        (
            "폴더/Rule.md",
            &["그림 노트.md | | [[자료\\|별칭]] | [[RULE]] |"],
        ),
        ("폴더/하위/노트.md", &[]),
        ("폴더/빈 글.md", &[]),
    ];
    for (path, expected) in expected {
        assert_eq!(links(path), expected, "{path}");
    }
}

#[test]
fn tags_and_properties_pick_the_expected_notes() {
    let (_folder, index) = sample();
    let tags: Vec<_> = index
        .tags()
        .into_iter()
        .map(|(t, n)| format!("{t} {n}"))
        .collect();
    assert_eq!(tags, ["계획 3", "계획/내년 1", "계획/올해 1", "회의 3"]);
    for (tag, expected) in [
        (
            "계획",
            &["폴더/하위/노트.md", "회의/첫 모임.md", "규칙.md"][..],
        ),
        ("계획/올해", &["회의/첫 모임.md"]),
        ("계획/올", &[]),
        (
            "회의",
            &["폴더/하위/노트.md", "회의/자료.md", "회의/첫 모임.md"],
        ),
        ("2026", &[]),
    ] {
        assert_eq!(paths(&index.tagged(tag)), expected, "{tag}");
    }
    for (name, text, expected) in [
        (
            "상태",
            "진행",
            &["폴더/하위/노트.md", "회의/첫 모임.md"][..],
        ),
        ("상태", "끝", &["자료.md"]),
        ("참석", "나래", &["회의/첫 모임.md", "자료.md"]),
        ("참석", "가람, 나래", &[]),
        ("날짜", "2026-12-23", &["회의/첫 모임.md"]),
        ("끝남", "TRUE", &["폴더/하위/노트.md"]),
        ("tags", "회의", &[]),
    ] {
        assert_eq!(paths(&index.with(name, text)), expected, "{name} {text}");
    }
}

fn told(meta: &Meta, text: &str) -> Vec<String> {
    let state = |task: &kestrel_vault::Task| {
        let mark = &text[task.at - 1..task.at + 2];
        assert_eq!(mark != "[ ]", task.done, "{mark}");
        format!("{} {}", if task.done { "끝" } else { "할" }, task.text)
    };
    meta.tasks.iter().map(state).collect()
}

#[test]
fn tasks_keep_their_state_and_their_words() {
    let text = "---\n목록: \"- [ ] 속성\"\n---\n\
                - [ ] **굵은** 일과 [[자료|링크]]\n  이어진 줄\n  - [x] 안쪽\n    1. [X] 번호\n\
                - [-] 아니다\n- [ ]붙은 것\n- 보통\n\n```\n- [ ] 코드\n```\n\n> - [ ] 인용\n\n\
                > [!note] 알림\n> - [x] 알림 속\n\n`- [ ] 글`\n\n* [ ] 별\n";
    let expected = [
        "할 굵은 일과 링크 이어진 줄",
        "끝 안쪽",
        "끝 번호",
        "할 인용",
        "끝 알림 속",
        "할 별",
    ];
    assert_eq!(told(&Meta::read("가.md", text), text), expected);
    let many = "- [ ] 일\n".repeat(10_001);
    assert_eq!(Meta::read("가.md", &many).tasks.len(), 10_000);
    let long = format!("- [ ] {}\n", "가".repeat(200));
    assert_eq!(Meta::read("가.md", &long).tasks[0].text.len(), 240);
}

#[test]
fn random_vaults_have_every_task_once() {
    for seed in 0..60 {
        let mut rng = Rng::from_seed(seed);
        let folder = Temp::new();
        let mut expected = Vec::new();
        for note in 0..8 {
            let (mut text, mut tasks, mut depth) = (String::new(), Vec::new(), 0);
            for line in 0..rng.below(20) {
                let done = rng.below(2) == 1;
                let task = format!("[{}] 일 {line}", if done { "x" } else { " " });
                let kept = format!("{} 일 {line}", if done { "끝" } else { "할" });
                match rng.below(6) {
                    0 => text += &format!("\n글 {task}\n\n"),
                    1 => text += &format!("\n```\n- {task}\n```\n\n"),
                    2 => {
                        text += &format!("\n글\n\n> - {task}\n\n글\n\n");
                        tasks.push(kept);
                    }
                    _ => {
                        let deeper = if text.ends_with("\n\n") || text.is_empty() {
                            0
                        } else {
                            rng.below(depth + 2)
                        };
                        text += &format!("{}- {task}\n", "  ".repeat(deeper as usize));
                        tasks.push(kept);
                        depth = deeper;
                    }
                }
            }
            let path = format!("{note}.md");
            folder.write(&path, &text);
            if !tasks.is_empty() {
                expected.push((path, tasks));
            }
        }
        let vault = folder.vault();
        let mut index = Index::default();
        index.list(vault.scan().unwrap());
        let look = |path: &str, _: &str, meta| {
            index.put(path, meta);
            true
        };
        Watch::new(folder.vault()).look(&mut { look }).unwrap();
        let found = index.tasks().map(|(entry, tasks)| {
            let text = vault.read(&entry.path).unwrap();
            let meta = Meta {
                tasks: tasks.to_vec(),
                ..Meta::default()
            };
            (entry.path.clone(), told(&meta, &text))
        });
        assert_eq!(found.collect::<Vec<_>>(), expected, "{seed}");
    }
}

#[test]
fn links_match_a_plain_search_in_random_vaults() {
    let names = ["가", "나", "다", "라", "마"];
    let folders = ["", "가/", "나/", "나/다/"];
    for seed in 0..60 {
        let mut rng = Rng::from_seed(seed);
        let folder = Temp::new();
        let mut pick = |list: &[&str]| (*rng.pick(list).unwrap()).to_owned();
        let mut texts = Vec::new();
        for _ in 0..14 {
            let path = format!("{}{}", pick(&folders), pick(&names));
            let line = |pick: &mut dyn FnMut(&[&str]) -> String| {
                let (folder, name) = (pick(&folders), pick(&names));
                match pick(&["이름", "경로", "뿌리"]).as_str() {
                    "이름" => (format!("[[{name}]]"), name, false),
                    "경로" => (
                        format!("[[{folder}{name}]]"),
                        format!("{folder}{name}"),
                        false,
                    ),
                    _ => (
                        format!("[글](/{folder}{name}.md)"),
                        format!("{folder}{name}"),
                        true,
                    ),
                }
            };
            let lines: Vec<_> = (0..4).map(|_| line(&mut pick)).collect();
            texts.retain(|(known, _)| *known != path);
            texts.push((path, lines));
        }
        for (path, lines) in &texts {
            let lines: Vec<_> = lines.iter().map(|(line, ..)| line.as_str()).collect();
            folder.write(&format!("{path}.md"), lines.join("\n\n"));
        }
        let vault = folder.vault();
        let mut index = Index::default();
        index.list(vault.scan().unwrap());
        for (path, _) in &texts {
            let path = format!("{path}.md");
            index.put(&path, Some(Meta::read(&path, &vault.read(&path).unwrap())));
        }
        let entries: Vec<_> = index.notes().cloned().collect();
        let resolve = |name: &str, exact: bool| {
            let by_path = entries.iter().find(|e| e.path == format!("{name}.md"));
            by_path.or_else(|| entries.iter().find(|e| !exact && e.title == name))
        };
        for entry in &entries {
            let mut expected = BTreeSet::new();
            for (source, lines) in &texts {
                for (at, (_, name, exact)) in lines.iter().enumerate() {
                    let source = format!("{source}.md");
                    if resolve(name, *exact) == Some(entry) && source != entry.path {
                        expected.insert((source, at));
                    }
                }
            }
            let found = index.links_to(&entry.path).into_iter();
            let found: BTreeSet<_> = found
                .flat_map(|(source, links)| {
                    let text = vault.read(&source.path).unwrap();
                    let row = move |line: usize| text[..line].matches("\n\n").count();
                    links
                        .into_iter()
                        .map(move |link| (source.path.clone(), row(link.line)))
                })
                .collect();
            assert_eq!(found, expected, "{seed} {}", entry.path);
        }
    }
}

#[test]
fn a_watch_reports_only_what_changed() {
    let folder = Temp::new();
    folder.write("하나.md", "[[둘]]");
    folder.write("둘.md", "글");
    folder.write("깨짐.md", b"\xff\xfe");
    let most = format!("[[둘]]{}", " ".repeat(MAX_INDEXED_NOTE_BYTES as usize - 7));
    folder.write("넘침.md", format!("{most} "));
    folder.write("가득.md", most);
    let mut watch = Watch::new(folder.vault());
    let look = |watch: &mut Watch| {
        let mut found = Vec::new();
        let changed = watch.look(&mut |path, text, meta| {
            assert_eq!(meta.is_none(), text.is_empty(), "{path}");
            found.push((path.to_owned(), meta.map(|meta| meta.links.len())));
            true
        });
        (changed.unwrap(), found)
    };
    let one = |path: &str, links| (path.to_owned(), links);
    let all = vec![
        one("가득.md", Some(1)),
        one("깨짐.md", None),
        one("넘침.md", None),
        one("둘.md", Some(0)),
        one("하나.md", Some(1)),
    ];
    assert_eq!(look(&mut watch), (true, all));
    assert_eq!(look(&mut watch), (false, Vec::new()));
    folder.write("둘.md", "[[하나]]");
    assert_eq!(look(&mut watch), (false, vec![one("둘.md", Some(1))]));
    fs::rename(folder.0.join("둘.md"), folder.0.join("셋.md")).unwrap();
    assert_eq!(look(&mut watch), (true, vec![one("셋.md", Some(1))]));
    assert!(watch.knows("셋.md") && !watch.knows("둘.md"));
    let locked = folder.0.join("잠김.md");
    fs::write(&locked, "[[셋]]").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(look(&mut watch), (true, Vec::new()));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(look(&mut watch), (false, vec![one("잠김.md", Some(1))]));
    let mut fresh = Watch::new(folder.vault());
    let mut seen = 0;
    fresh
        .look(&mut |_, _, _| {
            seen += 1;
            false
        })
        .unwrap();
    assert_eq!(seen, 1);
    let mut found = Vec::new();
    folder.write("하나.md", "글");
    assert!(watch.look_at("하나.md", &mut |path, _, _| {
        found.push(path.to_owned());
        true
    }));
    assert!(watch.look_at("../하나.md", &mut |path, _, _| {
        found.push(path.to_owned());
        true
    }));
    assert_eq!(found, ["하나.md"]);
}

#[test]
fn gone_notes_leave_the_index() {
    let (folder, mut index) = sample();
    fs::remove_file(folder.0.join("회의/첫 모임.md")).unwrap();
    assert!(index.list(folder.vault().scan().unwrap()));
    assert!(!index.list(folder.vault().scan().unwrap()));
    assert!(index.links_to("규칙.md").is_empty());
    assert_eq!(index.tagged("계획").len(), 2);
    folder.write("회의/첫 모임.md", "");
    index.list(folder.vault().scan().unwrap());
    assert!(index.links_to("규칙.md").is_empty());
    assert!(index.put("규칙.md", None));
    assert!(!index.put("규칙.md", None));
    assert!(index.links_to("회의/첫 모임.md").len() == 1);
}

#[test]
fn one_note_cannot_fill_the_index() {
    let line = |n: usize| format!("[[{n}{}]] #태그{n}\n", "가".repeat(100));
    let text: String = (0..12_000).map(line).collect();
    let front: String = (0..300)
        .map(|n| format!("이름{n}: {}\n", "값".repeat(200)))
        .collect();
    let meta = Meta::read("가.md", &format!("---\n{front}---\n{text}"));
    assert_eq!(
        (meta.links.len(), meta.tags.len(), meta.properties.len()),
        (10_000, 1_000, 200)
    );
    assert!(meta.links.iter().all(|link| link.text.len() <= 240));
    assert!(
        meta.properties
            .iter()
            .all(|p| p.value.to_string().len() <= 240)
    );
}

#[test]
fn only_an_organized_note_carries_the_digest_of_its_body() {
    use kestrel_base::sha256::digest;
    let read = |text: &str| {
        let document = kestrel_md::parse(text).unwrap();
        Meta::of("가.md", text, &document).digest
    };
    for (front, rest) in [
        ("---\ntype: organized\n---\n", "\n# 글\n"),
        ("---\r\ntype: organized\r\n---\r\n", "글\r\n"),
        ("---\nstatus: kept\ntype: organized\n---\n", "\n# 글\n"),
        ("---\ntype: organized\n---", ""),
    ] {
        let text = format!("{front}{rest}");
        assert_eq!(read(&text), Some(digest(rest.as_bytes())), "{text:?}");
        assert_eq!(kestrel_vault::body(&text), rest);
    }
    for text in [
        "# 글\n",
        "---\ntype: session\n---\n글\n",
        "---\ntype: [organized, 가]\n---\n",
    ] {
        assert_eq!(read(text), None, "{text:?}");
    }
    assert_eq!(kestrel_vault::body("# 글\n"), "# 글\n");
}

#[test]
fn hostile_notes_are_read_in_time() {
    let one_line = "[[가]] ".repeat(200_000);
    let spaces = " ".repeat(1 << 20) + &"[[가]] ".repeat(100_000);
    let front = format!("---\n{}---\n", "[[\n".repeat(400_000));
    let front_links = format!("---\n{}---\n", "가: [[나]]\n".repeat(100_000));
    for text in [one_line, spaces, front, front_links] {
        let document = kestrel_md::parse(&text).unwrap();
        let clock = Instant::now();
        let meta = Meta::of("가.md", &text, &document);
        assert!(is_within(
            &text[..8],
            clock.elapsed(),
            Duration::from_secs(1)
        ));
        assert!(meta.links.len() <= 10_000);
    }
}

#[test]
fn ten_thousand_notes_are_indexed_in_time() {
    let folder = Temp::new();
    let body = "글이 이어지는 한 문단이다. ".repeat(40);
    for n in 0..10_000 {
        let links: String = (1..=10)
            .map(|k| format!("[[노트 {}]] ", (n * 7 + k) % 10_000))
            .collect();
        let text = format!(
            "---\n상태: {}\n---\n# 노트 {n}\n\n{links}\n\n{body}\n#묶음/{}\n",
            n % 3,
            n % 20
        );
        folder.write(&format!("폴더 {}/노트 {n}.md", n % 100), text);
    }
    let vault = folder.vault();
    let mut index = Index::default();
    index.list(vault.scan().unwrap());
    let mut watch = Watch::new(vault);
    let clock = Instant::now();
    watch
        .look(&mut |path, _, meta| {
            index.put(path, meta);
            true
        })
        .unwrap();
    let first = clock.elapsed();
    let clock = Instant::now();
    watch
        .look(&mut |_, _, _| panic!("nothing changed"))
        .unwrap();
    let again = clock.elapsed();
    let clock = Instant::now();
    let links = index.links_to("폴더 0/노트 0.md").len();
    let ask = clock.elapsed();
    assert_eq!(links, 10);
    assert_eq!(index.tagged("묶음").len(), 10_000);
    assert_eq!(
        index
            .entries()
            .iter()
            .filter(|e| e.kind == Kind::Note)
            .count(),
        10_000
    );
    let quick = first < Duration::from_secs(9) && again < Duration::from_secs(3);
    assert!(
        quick && ask < Duration::from_millis(500),
        "first {first:?} again {again:?} ask {ask:?}"
    );
}

#[test]
fn endless_tags_are_listed_up_to_the_limits() {
    let folder = Temp::new();
    let deep = (1..=20)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join("/");
    folder.write("가.md", format!("#가/{deep}\n"));
    for note in 0..11 {
        let tags: String = (0..1_000)
            .map(|n| format!("#나{} ", note * 1_000 + n))
            .collect();
        folder.write(&format!("나{note}.md"), tags);
    }
    let vault = folder.vault();
    let mut index = Index::default();
    index.list(vault.scan().unwrap());
    let read = |path: &str| Meta::read(path, &vault.read(path).unwrap());
    index.put("가.md", Some(read("가.md")));
    let tags = index.tags();
    assert_eq!(tags.len(), 9);
    assert_eq!(tags[7].0, "가/1/2/3/4/5/6/7");
    assert_eq!(tags[8].0, format!("가/{deep}"));
    for note in 0..11 {
        let path = format!("나{note}.md");
        index.put(&path, Some(read(&path)));
    }
    assert_eq!(index.tags().len(), MAX_LISTED_TAGS);
    let often = format!(
        "---\nTAGS: 하나 #둘/, 3\n---\n{}#넷\n",
        "#하나 ".repeat(2_000)
    );
    assert_eq!(Meta::read("다.md", &often).tags, ["하나", "둘", "넷"]);
}
