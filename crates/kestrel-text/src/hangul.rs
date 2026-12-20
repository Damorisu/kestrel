use std::borrow::Cow;

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

pub const INITIALS: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

fn syllable_index(c: char) -> Option<u32> {
    u32::from(c).checked_sub(S_BASE).filter(|&i| i < S_COUNT)
}

fn l_index(c: char) -> Option<u32> {
    u32::from(c).checked_sub(L_BASE).filter(|&i| i < L_COUNT)
}

fn v_index(c: char) -> Option<u32> {
    u32::from(c).checked_sub(V_BASE).filter(|&i| i < V_COUNT)
}

fn t_index(c: char) -> Option<u32> {
    u32::from(c)
        .checked_sub(T_BASE)
        .filter(|&i| (1..T_COUNT).contains(&i))
}

fn compose_lv_t(lv: char, t: char) -> Option<char> {
    let s_idx = syllable_index(lv)?;
    if !s_idx.is_multiple_of(T_COUNT) {
        return None;
    }
    let t_idx = t_index(t)?;
    char::from_u32(S_BASE + s_idx + t_idx)
}

fn compat_initial(c: char) -> Option<u8> {
    INITIALS
        .binary_search(&c)
        .ok()
        .and_then(|i| u8::try_from(i).ok())
}

fn compound_final(c: char) -> Option<(char, char)> {
    match c {
        'ㄳ' => Some(('ㄱ', 'ㅅ')),
        'ㄵ' => Some(('ㄴ', 'ㅈ')),
        'ㄶ' => Some(('ㄴ', 'ㅎ')),
        'ㄺ' => Some(('ㄹ', 'ㄱ')),
        'ㄻ' => Some(('ㄹ', 'ㅁ')),
        'ㄼ' => Some(('ㄹ', 'ㅂ')),
        'ㄽ' => Some(('ㄹ', 'ㅅ')),
        'ㄾ' => Some(('ㄹ', 'ㅌ')),
        'ㄿ' => Some(('ㄹ', 'ㅍ')),
        'ㅀ' => Some(('ㄹ', 'ㅎ')),
        'ㅄ' => Some(('ㅂ', 'ㅅ')),
        _ => None,
    }
}

pub fn compose(l: char, v: char, t: Option<char>) -> Option<char> {
    let l_idx = l_index(l)?;
    let v_idx = v_index(v)?;
    let t_idx = match t {
        Some(ch) => t_index(ch)?,
        None => 0,
    };
    char::from_u32(S_BASE + l_idx * N_COUNT + v_idx * T_COUNT + t_idx)
}

pub fn decompose(c: char) -> Option<(char, char, Option<char>)> {
    let s_idx = syllable_index(c)?;
    let l = char::from_u32(L_BASE + s_idx / N_COUNT)?;
    let v = char::from_u32(V_BASE + (s_idx % N_COUNT) / T_COUNT)?;
    let t_idx = s_idx % T_COUNT;
    let t = if t_idx == 0 {
        None
    } else {
        Some(char::from_u32(T_BASE + t_idx)?)
    };
    Some((l, v, t))
}

pub fn to_nfc(text: &str) -> Cow<'_, str> {
    let mut out: Option<String> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((idx, c)) = chars.next() {
        let composed = if l_index(c).is_some()
            && let Some(&(_, v)) = chars.peek()
            && v_index(v).is_some()
        {
            chars.next();
            let t = chars
                .peek()
                .filter(|&&(_, ch)| t_index(ch).is_some())
                .map(|&(_, ch)| ch);
            if t.is_some() {
                chars.next();
            }
            compose(c, v, t)
        } else if let Some(&(_, t)) = chars.peek()
            && let Some(lv_t) = compose_lv_t(c, t)
        {
            chars.next();
            Some(lv_t)
        } else {
            None
        };
        if let Some(ch) = composed {
            let buf = out.get_or_insert_with(|| {
                let mut s = String::with_capacity(text.len());
                if let Some(prefix) = text.get(..idx) {
                    s.push_str(prefix);
                }
                s
            });
            buf.push(ch);
        } else if let Some(buf) = &mut out {
            buf.push(c);
        }
    }
    match out {
        Some(s) => Cow::Owned(s),
        None => Cow::Borrowed(text),
    }
}

pub fn to_nfd(text: &str) -> Cow<'_, str> {
    let mut out: Option<String> = None;
    for (idx, c) in text.char_indices() {
        if let Some((l, v, t)) = decompose(c) {
            let buf = out.get_or_insert_with(|| {
                let mut s = String::with_capacity(text.len());
                if let Some(prefix) = text.get(..idx) {
                    s.push_str(prefix);
                }
                s
            });
            buf.push(l);
            buf.push(v);
            if let Some(trailing) = t {
                buf.push(trailing);
            }
        } else if let Some(buf) = &mut out {
            buf.push(c);
        }
    }
    match out {
        Some(s) => Cow::Owned(s),
        None => Cow::Borrowed(text),
    }
}

pub fn initial(c: char) -> Option<u8> {
    if let Some(s_idx) = syllable_index(c) {
        return u8::try_from(s_idx / N_COUNT).ok();
    }
    if let Some(l_idx) = l_index(c) {
        return u8::try_from(l_idx).ok();
    }
    compat_initial(c)
}

pub fn initials_query(query: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for c in query.chars() {
        if c.is_whitespace() {
            continue;
        }
        if let Some(idx) =
            compat_initial(c).or_else(|| l_index(c).and_then(|i| u8::try_from(i).ok()))
        {
            out.push(idx);
        } else if let Some((a, b)) = compound_final(c)
            && let (Some(first), Some(second)) = (compat_initial(a), compat_initial(b))
        {
            out.push(first);
            out.push(second);
        } else {
            return None;
        }
    }
    (!out.is_empty()).then_some(out)
}

pub fn matches_initials(text: &str, query: &[u8]) -> bool {
    let Some(&first) = query.first() else {
        return false;
    };
    if query.iter().any(|&q| usize::from(q) >= INITIALS.len()) {
        return false;
    }
    if query.len() == 1 {
        return text.chars().any(|c| initial(c) == Some(first));
    }
    let mut prefix = Vec::with_capacity(query.len());
    prefix.push(0usize);
    let mut len = 0usize;
    for &byte in query.iter().skip(1) {
        while len > 0 && query.get(len) != Some(&byte) {
            len = prefix.get(len - 1).copied().unwrap_or(0);
        }
        if query.get(len) == Some(&byte) {
            len += 1;
        }
        prefix.push(len);
    }
    let mut matched = 0usize;
    for c in text.chars() {
        if c.is_whitespace() {
            continue;
        }
        let Some(init) = initial(c) else {
            matched = 0;
            continue;
        };
        while matched > 0 && query.get(matched) != Some(&init) {
            matched = prefix.get(matched - 1).copied().unwrap_or(0);
        }
        if query.get(matched) == Some(&init) {
            matched += 1;
            if matched == query.len() {
                return true;
            }
        }
    }
    false
}
