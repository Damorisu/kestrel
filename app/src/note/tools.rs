use super::{Notes, Store, inside, ledger};
use crate::daemon::is_secret;
use kestrel_guard::mask_text;
use kestrel_mcp::Action;
use kestrel_proto::{MAX_EVIDENCE, Verdict};
use kestrel_sys::apple::CfString;
use kestrel_vault::{Error, Vault, stem};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(crate) const MISSING: &str = "그런 노트가 없습니다";
pub(crate) const INDEXING: &str = "색인하는 중입니다. 잠시 뒤 다시 부르세요";
const SIZE: usize = 32 << 10;
const PLAIN: &str = "요구 원장이 아닙니다. 속성 type: ledger와 번호·원문·판정 기준·상태·증거 열의 표가 있어야 합니다";
const MAX_NAMES: usize = 50;

pub(crate) struct Claim {
    pub(crate) path: String,
    pub(crate) item: String,
    pub(crate) verdict: Verdict,
    pub(crate) evidence: String,
}

pub(crate) enum Outcome {
    Text(String),
    Claimed(Claim),
    Refused(String),
    Saved(Box<kestrel_proto::Organized>),
    Gathered(Vec<kestrel_proto::Excerpt>),
    Ask(Vault, String, String),
}
type Answer = Result<Outcome, &'static str>;

fn visible(path: &str, folder: &str) -> bool {
    !path.chars().any(char::is_control) && !is_secret(Path::new(stem(path))) && inside(path, folder)
}

fn page(text: &str, from: usize, count: usize) -> String {
    let mut out = String::new();
    for (i, line) in mask_text(text)
        .split_inclusive('\n')
        .skip(from - 1)
        .enumerate()
    {
        if i == count || out.len() + line.len() > SIZE {
            let mut next = from + i;
            if i == 0 {
                out.push_str(line.split_at(line.floor_char_boundary(SIZE)).0);
                next += 1;
            }
            out.push_str(&format!("\n다음 줄 {next}"));
            break;
        }
        out.push_str(line);
    }
    out
}

fn masked_evidence(evidence: &str) -> String {
    let masked = mask_text(evidence);
    let line = masked.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars()
        .take(MAX_EVIDENCE)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn claim(text: &str, path: &str, item: &str, (verdict, evidence): (Verdict, &str)) -> Answer {
    let items = ledger::read(text).ok_or(PLAIN)?;
    if !items.iter().any(|one| one.name == item) {
        let names = items.iter().take(MAX_NAMES);
        let names: Vec<_> = names.map(|one| mask_text(&one.name)).collect();
        let why = format!("그런 번호가 없습니다. 있는 번호: {}", names.join(", "));
        return Ok(Outcome::Refused(why));
    }
    Ok(Outcome::Claimed(Claim {
        path: path.to_owned(),
        item: item.to_owned(),
        verdict,
        evidence: masked_evidence(evidence),
    }))
}

pub(crate) fn append(vault: &Vault, path: &str, text: &str) -> Answer {
    static WRITES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _writing = WRITES.lock().map_err(|_| "저장하지 못했습니다")?;
    retry(
        text,
        || vault.read(path),
        |old, new| vault.save(path, old, new),
    )
}

fn retry(
    text: &str,
    mut read: impl FnMut() -> Result<String, Error>,
    mut save: impl FnMut(&str, &str) -> Result<(), Error>,
) -> Answer {
    for _ in 0..=3 {
        let seen = read().map_err(|_| MISSING)?;
        let mut next = seen.clone();
        if !seen.is_empty() && !seen.ends_with('\n') {
            next.push('\n')
        }
        next.push_str(text);
        match save(&seen, &next) {
            Ok(()) => return Ok(Outcome::Text(format!("{}줄", next.lines().count()))),
            Err(Error::Changed) => continue,
            Err(Error::Missing) => return Err(MISSING),
            Err(_) => return Err("저장하지 못했습니다"),
        }
    }
    Err("노트가 계속 바뀌어 저장하지 못했습니다")
}

impl Notes {
    pub(crate) fn tool(&mut self, folder: &str, action: Action, until: Instant) -> Answer {
        let folder = CfString::nfc(folder).map_err(|_| MISSING)?;
        let Store::Folder(vault) = &self.store else {
            return Err(MISSING);
        };
        let names = || {
            self.index.notes().filter_map(|e| {
                let name = CfString::nfc(&e.path).ok()?;
                visible(&name, &folder).then_some((&e.path, name))
            })
        };
        let read = |path: &str| {
            let path = CfString::nfc(path).map_err(|_| MISSING)?;
            if !visible(&path, &folder) {
                return Err(MISSING);
            }
            let actual = names().find(|(_, name)| *name == path).ok_or(MISSING)?.0;
            let seen = vault.read(actual).map_err(|_| MISSING)?;
            Ok((actual, seen))
        };
        match action {
            Action::List(sub) => {
                if sub == Some("") {
                    return Err(MISSING);
                }
                let sub = sub
                    .map(CfString::nfc)
                    .transpose()
                    .map_err(|_| MISSING)?
                    .unwrap_or_else(|| folder.clone());
                let mut listed = vec![];
                let mut count = 0;
                for (path, name) in names() {
                    if inside(&name, &sub) && vault.stamp(path).is_ok() {
                        count += 1;
                        if count <= 500 {
                            listed.push(path.clone())
                        }
                    }
                }
                if count == 0 && !sub.is_empty() {
                    return Err(MISSING);
                }
                if count > 500 {
                    listed.push(format!("외 {}개", count - 500))
                }
                Ok(Outcome::Text(listed.join("\n")))
            }
            Action::Read(path, from, count) => {
                let (_, seen) = read(path)?;
                Ok(Outcome::Text(page(&seen, from, count)))
            }
            Action::Propose {
                path,
                item,
                verdict,
                evidence,
            } => {
                let (actual, seen) = read(path)?;
                claim(&seen, actual, item, (verdict, &evidence))
            }
            Action::Append(path, text) => {
                let (actual, _) = read(path)?;
                Ok(Outcome::Ask(
                    vault.try_clone().map_err(|_| MISSING)?,
                    actual.clone(),
                    text.into(),
                ))
            }
            Action::Search(query, limit) => {
                let scope = names().map(|(p, _)| p.clone()).collect();
                self.ask_within(query, Some(scope));
                let answer = loop {
                    if let Some(answer) = self.answer() {
                        break answer;
                    }
                    if Instant::now() >= until {
                        return Err(INDEXING);
                    }
                    thread::sleep(Duration::from_millis(4));
                    self.watch(Instant::now(), true).map_err(|_| MISSING)?;
                };
                let mut out = Vec::new();
                for place in answer.places.into_iter().take(limit) {
                    if place.lines.is_empty() {
                        if self.store.stamp(&place.path).is_ok() {
                            out.push(place.path)
                        }
                        continue;
                    }
                    let Ok(raw) = self.store.read(&place.path) else {
                        continue;
                    };
                    out.push(place.path);
                    let masked = mask_text(&raw);
                    for (at, _) in place.lines {
                        let Some(before) = raw.get(..at) else {
                            continue;
                        };
                        let line = before.matches('\n').count();
                        if let Some(s) = masked.lines().nth(line) {
                            out.push(format!(
                                "{} {}",
                                line + 1,
                                s.split_at(s.floor_char_boundary(2048)).0
                            ));
                        }
                    }
                }
                Ok(Outcome::Text(out.join("\n")))
            }
            _ => Err(MISSING),
        }
    }
}

pub(crate) fn admit(calls: &mut usize, waiting: usize) -> Result<(), &'static str> {
    if *calls >= 200 {
        return Err("한 차례에 200번까지 부를 수 있습니다");
    }
    *calls += 1;
    if waiting >= 4 {
        return Err("동시에 4개까지 부를 수 있습니다");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink, path::PathBuf};
    #[test]
    fn evidence_keeps_the_first_500_characters_after_masking() {
        let prefix = "가".repeat(MAX_EVIDENCE - 8);
        let original = format!("{prefix} TOKEN=x");
        assert_eq!(masked_evidence(&original), format!("{prefix} TOKEN=•"));
    }

    struct Root(PathBuf);
    impl Root {
        fn new() -> Self {
            let path = std::env::current_dir().unwrap().join(format!(
                "target-notes-{}",
                kestrel_base::id::Id::new().unwrap()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn scoped_search_masking_and_compare_before_append() {
        let root = Root::new();
        let folder = root.0.join("모임");
        fs::create_dir(&folder).unwrap();
        let file = folder.join("é.md");
        fs::write(&file, "첫 줄\n회의 ghp_0123456789abcdef\n셋").unwrap();
        for name in [
            "밖.md",
            "모임/.숨김.md",
            "모임/id_rsa.md",
            "모임/메일.pem.md",
            "모임/a.txt",
            "모임/두\n줄.md",
            "모임2.md",
        ] {
            fs::write(root.0.join(name), "회의").unwrap()
        }
        symlink(&file, folder.join("링크.md")).unwrap();
        symlink(&folder, folder.join("연결")).unwrap();
        let mut notes = Notes::folder(&root.0).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while !notes.indexed {
            assert!(Instant::now() < until);
            notes.watch(Instant::now(), true).unwrap();
            thread::sleep(Duration::from_millis(5));
        }
        let mut tool = |action| notes.tool("모임", action, until);
        for name in [
            "",
            "밖.md",
            "모임2.md",
            "/모임/é.md",
            "모임//é.md",
            "모임/../밖.md",
            "모임/.숨김.md",
            "모임/é.md\0",
            "모임/링크.md",
            "모임/연결/é.md",
            "모임/id_rsa.md",
            "모임/메일.pem.md",
            "모임/a.txt",
            "모임/두\n줄.md",
        ] {
            for action in [Action::Read(name, 1, 10), Action::Append(name, "끝")] {
                assert!(matches!(tool(action), Err(MISSING)), "{name}");
            }
        }
        assert!(matches!(tool(Action::List(Some("다른"))), Err(MISSING)));
        let Ok(Outcome::Text(list)) = tool(Action::List(None)) else {
            panic!()
        };
        assert_eq!(CfString::nfc(&list).unwrap(), "모임/é.md");
        let path = "모임/e\u{301}.md";
        for action in [Action::Search("회의", 20), Action::Read(path, 2, 1)] {
            let Ok(Outcome::Text(s)) = tool(action) else {
                panic!()
            };
            assert!(
                s.contains("회의")
                    && !s.contains("012345")
                    && !s.contains("밖")
                    && !s.contains("두\n줄")
                    && !s.contains("셋"),
                "{s}"
            );
        }
        let Ok(Outcome::Ask(vault, name, text)) = tool(Action::Append(path, "끝")) else {
            panic!()
        };
        assert!(!fs::read_to_string(&file).unwrap().contains("끝"));
        fs::write(&file, "바뀜").unwrap();
        assert!(matches!(append(&vault,&name,&text),Ok(Outcome::Text(s)) if s=="2줄"));
        assert_eq!(fs::read_to_string(&file).unwrap(), "바뀜\n끝");
        fs::remove_file(&file).unwrap();
        assert!(matches!(append(&vault, &name, &text), Err(MISSING)));
        assert!(!file.exists());
        symlink(root.0.join("밖.md"), &file).unwrap();
        assert!(matches!(append(&vault, &name, &text), Err(MISSING)));
        assert_eq!(fs::read_to_string(root.0.join("밖.md")).unwrap(), "회의");
    }

    #[test]
    fn listing_counts_only_allowed_notes_in_vault_order() {
        let root = Root::new();
        for i in 1..=502 {
            fs::write(root.0.join(format!("{i}.md")), "").unwrap()
        }
        fs::write(root.0.join("id_rsa.md"), "").unwrap();
        let vault = Vault::open(&root.0).unwrap();
        let mut notes = Notes::new(Store::Folder(vault)).unwrap();
        let Ok(Outcome::Text(list)) = notes.tool("", Action::List(None), Instant::now()) else {
            panic!()
        };
        assert_eq!(list.lines().count(), 501);
        assert!(list.starts_with("1.md\n2.md\n"));
        assert!(list.ends_with("500.md\n외 2개"));
    }

    #[test]
    fn pages_and_per_turn_limits() {
        let mut calls = 0;
        assert!(admit(&mut calls, 4).is_err());
        for _ in 1..200 {
            admit(&mut calls, 3).unwrap()
        }
        assert!(admit(&mut calls, 0).is_err());
        assert_eq!(page("하나\n둘\n셋", 2, 1), "둘\n\n다음 줄 3");
        assert_eq!(page("한", usize::MAX, 1000), "");
        assert!(page(&"한".repeat(SIZE), 1, 1000).ends_with("다음 줄 2"));
    }

    #[test]
    fn append_reloads_after_conflicts() {
        for conflicts in [1, 3, 4] {
            let mut reads = 0;
            let mut writes = 0;
            let result = retry(
                "끝",
                || {
                    reads += 1;
                    Ok(reads.to_string())
                },
                |old, new| {
                    writes += 1;
                    assert_eq!(old, writes.to_string());
                    assert_eq!(new, format!("{writes}\n끝"));
                    if writes <= conflicts {
                        Err(Error::Changed)
                    } else {
                        Ok(())
                    }
                },
            );
            assert_eq!(result.is_ok(), conflicts < 4);
            assert_eq!(reads, (conflicts + 1).min(4));
            assert_eq!(reads, writes);
        }
    }
}
