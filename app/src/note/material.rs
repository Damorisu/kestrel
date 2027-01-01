use super::{Notes, Study};
use kestrel_base::time::DateTime;
use kestrel_guard::mask_text;
use kestrel_proto::{Excerpt, MAX_ATTACHED, MAX_EXCERPT, MAX_EXCERPTS, Material};
use kestrel_vault::{Entry, stem, templates};
use std::collections::HashSet;

const DAY: i64 = 86_400;
const CUT: &str = "\n\n(뒤를 줄임)";

fn within(entry: &Entry, folder: &str) -> bool {
    let inside = entry.path.strip_prefix(folder);
    folder.is_empty() || inside.is_some_and(|rest| rest.starts_with('/'))
}

impl Notes {
    fn recent(&self, wanted: impl Fn(&Entry, i64) -> bool) -> Vec<String> {
        let drafts = templates(self.index.entries()).map(|entry| &entry.path);
        let drafts: HashSet<&String> = drafts.collect();
        let source = |entry: &&Entry| {
            let meta = self.index.meta(&entry.path);
            let organized = meta.is_some_and(|meta| meta.digest.is_some());
            !organized && !drafts.contains(&entry.path)
        };
        let notes = self.index.notes().filter(source);
        let mut notes: Vec<_> = notes
            .filter_map(|entry| {
                let changed = self.store.stamp(&entry.path).ok()??.modified();
                wanted(entry, changed).then_some((changed, &entry.path))
            })
            .collect();
        notes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let notes = notes.into_iter().take(MAX_EXCERPTS);
        notes.map(|(_, path)| path.clone()).collect()
    }

    fn piece(&self, name: &str, room: usize) -> Option<Excerpt> {
        let (path, place) = match name.split_once('#') {
            Some((path, place)) => (format!("{path}.md"), place),
            None => (name.to_owned(), ""),
        };
        let whole = mask_text(&self.store.read(&path).ok()?);
        let part = match place {
            "" => 0..whole.len(),
            place => Study::of(&path, &whole).ok()?.part(place)?,
        };
        let part = whole.get(part.start..part.end.min(whole.len()))?;
        let title = match place {
            "" => stem(&path).to_owned(),
            _ => name.to_owned(),
        };
        let mut excerpt = Excerpt::new(&title, part);
        let most = MAX_EXCERPT.min(room);
        if excerpt.text.len() > most {
            let end = most.checked_sub(CUT.len())?;
            let end = excerpt.text.floor_char_boundary(end);
            excerpt.text.truncate(end);
            excerpt.text.push_str(CUT);
        }
        (!excerpt.text.is_empty()).then_some(excerpt)
    }

    pub(crate) fn material(&self, from: &Material) -> Vec<Excerpt> {
        let names = match from {
            Material::Notes(names) => names.clone(),
            Material::Folder(folder) => self.recent(|entry, _| within(entry, folder)),
            Material::Days(days) => {
                let now = DateTime::now_utc().map_or(i64::MAX, |now| now.to_unix().0);
                let since = now.saturating_sub(DAY * i64::from(*days));
                self.recent(|_, changed| changed >= since)
            }
            Material::Agent(_) => Vec::new(),
        };
        let mut room = MAX_ATTACHED;
        let mut all = Vec::new();
        for name in names {
            let Some(excerpt) = self.piece(&name, room) else {
                continue;
            };
            room -= excerpt.text.len();
            all.push(excerpt);
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::time::{Duration, SystemTime};

    #[test]
    fn what_changed_last_comes_first_within_the_limits() {
        let name = format!("kestrel-material-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        for folder in ["모임", "모임 둘", "템플릿"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let write = |path: &str, text: &str, days: u64| {
            fs::write(root.join(path), text).unwrap();
            let changed = SystemTime::now() - Duration::from_secs(days * 86_400 + 60);
            let file = File::options().write(true).open(root.join(path)).unwrap();
            file.set_modified(changed).unwrap();
        };
        for day in 0..20 {
            write(&format!("모임/{day}.md"), &format!("{day}일 전\n"), day);
        }
        write("모임 둘/다른.md", "다른 모임\n", 1);
        write("템플릿/틀.md", "틀\n", 0);
        write("정리.md", "---\ntype: organized\n---\n글\n", 0);
        write("빈.md", " \n", 0);
        write("긴.md", &"가나다라\n".repeat(20_000), 40);
        let mut notes = Notes::folder(&root).unwrap();
        while !notes.indexed {
            notes.watch(std::time::Instant::now(), true).unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        let names = |from: &Material| -> Vec<String> {
            let all = notes.material(from).into_iter();
            all.map(|one| one.name).collect()
        };
        let meetings: Vec<_> = (0..16).map(|day| format!("모임/{day}")).collect();
        assert_eq!(names(&Material::Folder("모임".into())), meetings);
        assert_eq!(
            names(&Material::Days(2)),
            ["모임/0", "모임 둘/다른", "모임/1"]
        );
        let long = Material::Notes(vec!["긴.md".into(), "긴.md".into(), "모임/3.md".into()]);
        let long = notes.material(&long);
        let sizes: Vec<_> = long.iter().map(|one| one.text.len()).collect();
        assert!(
            sizes[0] <= MAX_EXCERPT && sizes[0] > MAX_EXCERPT - 8,
            "{sizes:?}"
        );
        assert!(
            long[0].text.ends_with("(뒤를 줄임)") && sizes.iter().sum::<usize>() <= MAX_ATTACHED
        );
        assert_eq!(
            names(&Material::Notes(vec!["../밖.md".into(), "없음".into()])),
            [""; 0]
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
