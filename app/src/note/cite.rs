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

    pub(super) fn part(&self, place: &str) -> Option<Range<usize>> {
        let place = place.rsplit('#').next().unwrap_or_default().trim();
        let Some(anchor) = place.strip_prefix('^').map(fold) else {
            let wanted = words(place);
            let alike = |title: &str| !wanted.is_empty() && words(title) == wanted;
            let mut all = self.headings();
            let exact = all.position(|(_, title, _)| title.trim() == place);
            let near = || self.headings().position(|(_, title, _)| alike(&title));
            let mut rest = self.headings().skip(exact.or_else(near)?);
            let (level, _, start) = rest.next()?;
            let next = rest.find(|(next, ..)| *next <= level);
            return Some(start..next.map_or(usize::MAX, |(.., at)| at));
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
        found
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
            let part = Study::of(&entry.path, &whole)?.part(&cited.place);
            part.ok_or(Error::Invalid("place"))?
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
        let fresh = study.headings().take(MAX_HEADINGS);
        let fresh = fresh.filter(|(_, title, _)| seen.insert(words(title)));
        let place = |title: &str| title.replace(UNLINKABLE, " ").trim().to_owned();
        Ok(fresh
            .map(|(level, title, _)| (level, place(&title)))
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
        assert_eq!(part(&text, "--"), None);
        assert_eq!(part(&text, &long), None);
        assert_eq!(part("#\n\n글\n", "(빈 제목)").unwrap(), "#\n\n글\n");
    }
}
