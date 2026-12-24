use kestrel_text::hangul::{compose, decompose, initial};

const OPEN_VOWELS: [(char, char); 7] = [
    ('\u{1169}', '\u{116A}'),
    ('\u{1169}', '\u{116B}'),
    ('\u{1169}', '\u{116C}'),
    ('\u{116E}', '\u{116F}'),
    ('\u{116E}', '\u{1170}'),
    ('\u{116E}', '\u{1171}'),
    ('\u{1173}', '\u{1174}'),
];

const FINALS: [(Option<char>, char); 27] = [
    (None, 'ㄱ'),
    (None, 'ㄲ'),
    (Some('\u{11A8}'), 'ㅅ'),
    (None, 'ㄴ'),
    (Some('\u{11AB}'), 'ㅈ'),
    (Some('\u{11AB}'), 'ㅎ'),
    (None, 'ㄷ'),
    (None, 'ㄹ'),
    (Some('\u{11AF}'), 'ㄱ'),
    (Some('\u{11AF}'), 'ㅁ'),
    (Some('\u{11AF}'), 'ㅂ'),
    (Some('\u{11AF}'), 'ㅅ'),
    (Some('\u{11AF}'), 'ㅌ'),
    (Some('\u{11AF}'), 'ㅍ'),
    (Some('\u{11AF}'), 'ㅎ'),
    (None, 'ㅁ'),
    (None, 'ㅂ'),
    (Some('\u{11B8}'), 'ㅅ'),
    (None, 'ㅅ'),
    (None, 'ㅆ'),
    (None, 'ㅇ'),
    (None, 'ㅈ'),
    (None, 'ㅊ'),
    (None, 'ㅋ'),
    (None, 'ㅌ'),
    (None, 'ㅍ'),
    (None, 'ㅎ'),
];

pub(crate) fn grows(typed: char, whole: char) -> bool {
    if typed == whole {
        return true;
    }
    match (decompose(typed), decompose(whole)) {
        (Some((l, v, None)), Some((first, vowel, _))) => {
            l == first && (v == vowel || OPEN_VOWELS.contains(&(v, vowel)))
        }
        (None, Some(_)) => initial(typed).is_some() && initial(typed) == initial(whole),
        _ => false,
    }
}

pub(crate) fn part_last(typed: char) -> Option<(char, char)> {
    let (l, v, last) = decompose(typed)?;
    let at = u32::from(last?).checked_sub(u32::from('\u{11A8}'))?;
    let (kept, moved) = FINALS.get(usize::try_from(at).ok()?)?;
    Some((compose(l, v, *kept)?, *moved))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_grow_only_the_way_they_are_typed() {
        let pairs = "ㅅ색 새색 고과 구궈 으의 회횡 가가 색색 ㄱ가";
        for pair in pairs.split(' ') {
            let mut letters = pair.chars();
            let (typed, whole) = (letters.next().unwrap(), letters.next().unwrap());
            assert!(grows(typed, whole), "{pair}");
        }
        for pair in "색새 색샌 가거 고가 과고 ㅅ가 가a a가 ㅏ가".split(' ') {
            let mut letters = pair.chars();
            let (typed, whole) = (letters.next().unwrap(), letters.next().unwrap());
            assert!(!grows(typed, whole), "{pair}");
        }
    }

    #[test]
    fn the_last_consonant_moves_to_the_next_letter() {
        let parts = "각가ㄱ 값갑ㅅ 닭달ㄱ 앉안ㅈ 있이ㅆ 힣히ㅎ";
        for part in parts.split(' ') {
            let letters: Vec<char> = part.chars().collect();
            assert_eq!(part_last(letters[0]), Some((letters[1], letters[2])));
        }
        for whole in ['가', 'ㄱ', 'a', '漢'] {
            assert_eq!(part_last(whole), None);
        }
    }
}
