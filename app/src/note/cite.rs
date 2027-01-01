use super::{MAX_HEADINGS, Notes, Study, heading_of, words};
use kestrel_md::{Block, Part, Span, parse};
use kestrel_proto::{Excerpt, MAX_EXCERPT, MAX_EXCERPTS};
use kestrel_ui::Id;
use kestrel_vault::{Entry, Error, Kind, Result, fold, stem};
use std::collections::HashSet;
use std::ops::Range;

const UNLINKABLE: [char; 4] = ['[', ']', '|', '#'];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cited {
    id: Id,
    pub(crate) name: String,
    place: String,
}

impl Study {
    fn headings(&self) -> impl Iterator<Item = (usize, String, usize)> {
        let blocks = self.document.blocks.iter();
        blocks.filter_map(|block| match &block.kind {
            kestrel_md::Kind::Heading { level, text } => {
                Some((usize::from(*level), heading_of(text), block.source.start))
            }
            _ => None,
        })
    }

    fn heading(&self, place: &str) -> Option<(usize, bool)> {
        let wanted = words(place);
        let alike = |title: &str| !wanted.is_empty() && words(title) == wanted;
        let mut all = self.headings();
        if let Some(exact) = all.position(|(_, title, _)| title.trim() == place) {
            return Some((exact, true));
        }
        let mut near = self.headings().enumerate();
        let first = near.find(|(_, (_, title, _))| alike(title))?.0;
        let is_only = !near.any(|(_, (_, title, _))| alike(&title));
        Some((first, is_only))
    }

    pub(super) fn part(&self, place: &str) -> Option<Range<usize>> {
        self.find(place).map(|(part, _)| part)
    }

    pub(super) fn sure_part(&self, place: &str) -> Result<Range<usize>> {
        match self.find(place) {
            Some((part, true)) => Ok(part),
            Some(_) => Err(Error::Invalid("alike")),
            None => Err(Error::Invalid("place")),
        }
    }

    fn find(&self, place: &str) -> Option<(Range<usize>, bool)> {
        let place = place.rsplit('#').next().unwrap_or_default().trim();
        let Some(anchor) = place.strip_prefix('^').map(fold) else {
            let (at, is_sure) = self.heading(place)?;
            let mut rest = self.headings().skip(at);
            let (level, _, start) = rest.next()?;
            let next = rest.find(|(next, ..)| *next <= level);
            let end = next.map_or(usize::MAX, |(.., at)| at);
            return Some((start..end, is_sure));
        };
        let mut found = None;
        let is_it = |block: &Block| block.anchor.as_deref().map(fold).as_ref() == Some(&anchor);
        self.document.visit(&mut |part| {
            if let Part::Block(block) = part
                && found.is_none()
                && is_it(block)
            {
                found = Some(block.source.clone());
            }
        });
        found.map(|part| (part, true))
    }
}

impl Notes {
    pub(crate) fn cited(&self, text: &str) -> Vec<Cited> {
        let Ok(document) = parse(text) else {
            return Vec::new();
        };
        let mut found: Vec<Cited> = Vec::new();
        document.visit(&mut |part| {
            let Part::Inline(inline) = part else {
                return;
            };
            let Span::Wiki { note, place, .. } = &inline.span else {
                return;
            };
            let entry = Some(note).filter(|note| !note.is_empty());
            let entry = entry.and_then(|note| self.index.named(note));
            let Some((entry, id)) = entry.and_then(|e| Some((e, *self.ids.get(&e.path)?))) else {
                return;
            };
            let place = place.clone().unwrap_or_default();
            let name = match place.as_str() {
                "" => stem(&entry.path).to_owned(),
                place => format!("{}#{place}", stem(&entry.path)),
            };
            let cited = Cited { id, name, place };
            if found.len() <= MAX_EXCERPTS && !found.contains(&cited) {
                found.push(cited);
            }
        });
        found
    }

    fn whole(&self, entry: &Entry, id: Id) -> Result<String> {
        match self.get(Some(id)) {
            Some(note) => Ok(note.editor.text().to_owned()),
            None => self.store.read(&entry.path),
        }
    }

    pub(crate) fn excerpt(&self, cited: &Cited) -> Result<Excerpt> {
        let entry = self.entry(cited.id).ok_or(Error::Missing)?;
        let whole = self.whole(entry, cited.id)?;
        let part = if cited.place.is_empty() {
            0..whole.len()
        } else {
            Study::of(&entry.path, &whole)?.sure_part(&cited.place)?
        };
        let part = whole.get(part.start..part.end.min(whole.len()));
        let excerpt = Excerpt::new(&cited.name, part.unwrap_or_default());
        match excerpt.text.len() {
            0 => Err(Error::Invalid("blank")),
            1..=MAX_EXCERPT => Ok(excerpt),
            _ => Err(Error::Limit("excerpt")),
        }
    }

    pub(crate) fn link_to(&self, id: Id) -> Option<String> {
        let entry = self.entry(id).filter(|entry| entry.kind == Kind::Note)?;
        let name = stem(&entry.path);
        (!name.contains(UNLINKABLE)).then(|| name.to_owned())
    }

    pub(crate) fn places(&self, id: Id) -> Result<Vec<(usize, String)>> {
        let entry = self.entry(id).ok_or(Error::Missing)?;
        let study = Study::of(&entry.path, &self.whole(entry, id)?)?;
        let mut seen = HashSet::new();
        let place = |title: &str| title.replace(UNLINKABLE, " ").trim().to_owned();
        let all = study.headings().take(MAX_HEADINGS);
        let all = all.map(|(level, title, _)| (level, place(&title)));
        Ok(all
            .filter(|(_, title)| seen.insert(title.clone()))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(text: &str, place: &str) -> Option<String> {
        let part = Study::of("글.md", text).unwrap().part(place)?;
        text.get(part.start..part.end.min(text.len()))
            .map(str::to_owned)
    }

    #[test]
    fn a_part_ends_at_the_next_heading_however_many_come_before() {
        let many = "# 앞\n".repeat(MAX_HEADINGS - 1);
        let text = format!("{many}# 공개\n\n보임\n\n# 비공개\n\n숨김\n");
        assert_eq!(part(&text, "공개").unwrap(), "# 공개\n\n보임\n\n");
        assert_eq!(part(&text, "비공개").unwrap(), "# 비공개\n\n숨김\n");
    }

    #[test]
    fn the_very_heading_that_was_named_is_taken() {
        let long = "가".repeat(100);
        let titles = [
            &*format!("{long} A"),
            &format!("{long} B"),
            "값?",
            "값!",
            "!!",
            "??",
        ];
        let text: String = titles.iter().map(|one| format!("# {one}\n\n")).collect();
        for title in titles {
            assert_eq!(part(&text, title).unwrap(), format!("# {title}\n\n"));
        }
        assert_eq!(part(&text, "값").unwrap(), "# 값?\n\n");
        let study = Study::of("글.md", &text).unwrap();
        for (place, answer) in [
            ("값!", None),
            ("값", Some("alike")),
            ("없음", Some("place")),
        ] {
            let why = match study.sure_part(place) {
                Err(Error::Invalid(why)) => Some(why),
                _ => None,
            };
            assert_eq!(why, answer, "{place}");
        }
        assert_eq!(part(&text, "--"), None);
        assert_eq!(part(&text, &long), None);
        assert_eq!(part("#\n\n글\n", "(빈 제목)").unwrap(), "#\n\n글\n");
    }
}
