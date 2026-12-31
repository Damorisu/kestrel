use super::{Notes, Study, shorten, words};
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
    pub(super) fn part(&self, place: &str) -> Option<Range<usize>> {
        let place = shorten(place.rsplit('#').next().unwrap_or_default().trim());
        let Some(anchor) = place.strip_prefix('^').map(fold) else {
            let wanted = words(&place);
            let same = |title: &str| title == place || words(title) == wanted;
            let mut rest = self.outline.iter().skip_while(|h| !same(&h.title));
            let heading = rest.next()?;
            let next = rest.find(|next| next.level <= heading.level);
            return Some(heading.at..next.map_or(usize::MAX, |next| next.at));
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
            if found.len() < MAX_EXCERPTS && !found.contains(&cited) {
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
        let fresh = study
            .outline
            .iter()
            .filter(|h| seen.insert(words(&h.title)));
        let place = |title: &str| title.replace(UNLINKABLE, " ").trim().to_owned();
        Ok(fresh.map(|h| (h.level, place(&h.title))).collect())
    }
}
