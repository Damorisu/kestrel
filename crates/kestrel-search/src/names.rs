use crate::query::Want;
use crate::typing::part_last;
use kestrel_text::hangul::{INITIALS, initials_query, to_nfc};

type Word = Vec<Want>;
type Closeness = (u8, usize, usize);

struct Name {
    letters: Vec<(char, bool)>,
}

impl Name {
    fn read(&mut self, name: &str) {
        self.letters.clear();
        let (mut starts, mut small) = (true, false);
        for letter in to_nfc(name).chars() {
            if letter.is_whitespace() {
                starts = true;
                continue;
            }
            let first = starts || small && letter.is_uppercase();
            let lower = letter.to_lowercase();
            self.letters.extend(lower.map(|lower| (lower, first)));
            starts = !letter.is_alphanumeric();
            small = letter.is_lowercase();
        }
    }

    fn holds(&self, wanted: &[Want]) -> Option<u8> {
        let last = self.letters.len().checked_sub(wanted.len())?;
        let fits = |at: &usize| {
            let letters = self.letters.iter().skip(*at);
            wanted
                .iter()
                .zip(letters)
                .all(|(want, (c, _))| want.fits(*c))
        };
        let kind = |at: usize| match self.letters.get(at) {
            _ if at == 0 && last == 0 => 0,
            _ if at == 0 => 1,
            Some((_, true)) => 2,
            _ => 3,
        };
        (0..=last).filter(fits).map(kind).min()
    }

    fn scattered(&self, wanted: &[Want]) -> Option<usize> {
        let spelled = wanted.iter().all(|want| matches!(want, Want::Is(_)));
        if !spelled || wanted.len() < 2 {
            return None;
        }
        let mut left = wanted.iter().peekable();
        let end = self.letters.iter().position(|(letter, _)| {
            left.next_if(|want| want.fits(*letter));
            left.peek().is_none()
        })?;
        let mut left = wanted.iter().rev().peekable();
        let back = self.letters.iter().take(end + 1).rev();
        back.enumerate().find_map(|(span, (letter, _))| {
            left.next_if(|want| want.fits(*letter));
            left.peek().is_none().then_some(span)
        })
    }

    fn closeness(&self, words: &[Word], whole: &[Want]) -> Option<Closeness> {
        let length = self.letters.len();
        if let Some(kind) = self.holds(whole) {
            return Some((kind, 0, length));
        }
        if words.len() > 1 && words.iter().all(|word| self.holds(word).is_some()) {
            return Some((4, 0, length));
        }
        Some((5, self.scattered(whole)?, length))
    }
}

fn wanted(word: &str) -> Word {
    let mut wanted = Word::new();
    for letter in word.chars() {
        match initials_query(letter.encode_utf8(&mut [0; 4])) {
            Some(initials) => {
                let letters = initials
                    .iter()
                    .filter_map(|at| INITIALS.get(usize::from(*at)));
                wanted.extend(letters.map(|letter| Want::Grows(*letter)));
            }
            None => wanted.push(Want::Is(letter)),
        }
    }
    wanted
}

fn typed(words: &[Word]) -> Vec<Vec<Word>> {
    let last = words.last().and_then(|word| word.last());
    let Some(Want::Is(letter)) = last.copied() else {
        return Vec::new();
    };
    let parted = part_last(letter).map(|(kept, moved)| vec![Want::Is(kept), Want::Grows(moved)]);
    let ends = [Some(vec![Want::Grows(letter)]), parted];
    let with = |end: Word| {
        let mut words = words.to_vec();
        if let Some(word) = words.last_mut() {
            word.pop();
            word.extend(end);
        }
        words
    };
    ends.into_iter().flatten().map(with).collect()
}

pub fn rank<'a>(query: &str, names: impl Iterator<Item = &'a str> + Clone) -> Vec<usize> {
    let query = to_nfc(query).to_lowercase();
    let words: Vec<Word> = query.split_whitespace().map(wanted).collect();
    let mut ways = if query.ends_with(char::is_whitespace) {
        Vec::new()
    } else {
        typed(&words)
    };
    ways.insert(0, words);
    let mut name = Name {
        letters: Vec::new(),
    };
    for words in ways {
        let whole = words.concat();
        let mut found: Vec<(Closeness, usize)> = Vec::new();
        for (at, text) in names.clone().enumerate() {
            if whole.is_empty() {
                found.push(((0, 0, 0), at));
                continue;
            }
            name.read(text);
            found.extend(name.closeness(&words, &whole).map(|close| (close, at)));
        }
        if !found.is_empty() {
            found.sort_unstable();
            return found.into_iter().map(|(_, at)| at).collect();
        }
    }
    Vec::new()
}
