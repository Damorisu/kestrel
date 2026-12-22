use kestrel_ui::{Face, Font};
use std::{
    borrow::Borrow,
    collections::HashMap,
    hash::{Hash, Hasher},
    rc::Rc,
};

pub const MAX_CACHE_LINES: usize = 512;
pub const MAX_CACHE_BYTES: usize = 4_194_304;
pub(crate) const MAX_CACHE_FONTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FontKey {
    face: Face,
    pt_bits: u64,
}

impl FontKey {
    pub(crate) fn from_font(font: Font) -> Self {
        Self {
            face: font.face(),
            pt_bits: font.pt().to_bits(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LineKey {
    face: Face,
    pt_bits: u64,
    text: Rc<str>,
}

impl LineKey {
    pub(crate) fn new(font: Font, text: &str) -> Self {
        Self {
            face: font.face(),
            pt_bits: font.pt().to_bits(),
            text: Rc::from(text),
        }
    }
}

trait LineLookup {
    fn key_parts(&self) -> (Face, u64, &str);
}

impl LineLookup for LineKey {
    fn key_parts(&self) -> (Face, u64, &str) {
        (self.face, self.pt_bits, &self.text)
    }
}

impl Hash for LineKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key_parts().hash(state);
    }
}

struct BorrowedLineKey<'a>(Face, u64, &'a str);

impl LineLookup for BorrowedLineKey<'_> {
    fn key_parts(&self) -> (Face, u64, &str) {
        (self.0, self.1, self.2)
    }
}

impl<'a> Borrow<dyn LineLookup + 'a> for LineKey {
    fn borrow(&self) -> &(dyn LineLookup + 'a) {
        self
    }
}

impl PartialEq for dyn LineLookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.key_parts() == other.key_parts()
    }
}

impl Eq for dyn LineLookup + '_ {}

impl Hash for dyn LineLookup + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key_parts().hash(state);
    }
}

struct Node<K, V> {
    key: K,
    value: V,
    bytes: usize,
    prev: Option<usize>,
    next: Option<usize>,
}

pub(crate) struct Lru<K, V> {
    map: HashMap<K, usize>,
    nodes: Vec<Option<Node<K, V>>>,
    free: Vec<usize>,
    head: Option<usize>,
    tail: Option<usize>,
    max_entries: usize,
    max_bytes: usize,
    total_bytes: usize,
}

impl<K: Eq + Hash + Clone, V> Lru<K, V> {
    pub(crate) fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            map: HashMap::new(),
            nodes: Vec::new(),
            free: Vec::new(),
            head: None,
            tail: None,
            max_entries,
            max_bytes,
            total_bytes: 0,
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }

    #[cfg(test)]
    pub(crate) fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.nodes.clear();
        self.free.clear();
        self.head = None;
        self.tail = None;
        self.total_bytes = 0;
    }

    pub(crate) fn get_by<Q: ?Sized + Eq + Hash>(&mut self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        let &idx = self.map.get(key)?;
        self.move_to_front(idx);
        self.nodes
            .get(idx)
            .and_then(Option::as_ref)
            .map(|node| &node.value)
    }

    pub(crate) fn insert(&mut self, key: K, value: V, bytes: usize) -> bool {
        if self.max_entries == 0 || bytes > self.max_bytes {
            return false;
        }
        if let Some(&existing) = self.map.get(&key) {
            let old_bytes = self
                .nodes
                .get(existing)
                .and_then(Option::as_ref)
                .map_or(0, |node| node.bytes);
            if old_bytes == bytes {
                if let Some(Some(node)) = self.nodes.get_mut(existing) {
                    node.value = value;
                }
                self.move_to_front(existing);
                return true;
            }
            self.remove_slot(existing);
        }
        while self.map.len() >= self.max_entries
            || self
                .total_bytes
                .checked_add(bytes)
                .is_none_or(|sum| sum > self.max_bytes)
        {
            if !self.evict_tail() {
                return false;
            }
        }
        let old_head = self.head;
        let idx = match self.free.pop() {
            Some(slot) => slot,
            None => {
                let slot = self.nodes.len();
                self.nodes.push(None);
                slot
            }
        };
        if let Some(slot) = self.nodes.get_mut(idx) {
            *slot = Some(Node {
                key: key.clone(),
                value,
                bytes,
                prev: None,
                next: old_head,
            });
        } else {
            return false;
        }
        if let Some(head_idx) = old_head
            && let Some(Some(head_node)) = self.nodes.get_mut(head_idx)
        {
            head_node.prev = Some(idx);
        }
        self.head = Some(idx);
        if self.tail.is_none() {
            self.tail = Some(idx);
        }
        self.map.insert(key, idx);
        self.total_bytes += bytes;
        true
    }

    fn move_to_front(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        let Some((prev, next)) = self
            .nodes
            .get(idx)
            .and_then(Option::as_ref)
            .map(|node| (node.prev, node.next))
        else {
            return;
        };
        if let Some(p) = prev
            && let Some(Some(prev_node)) = self.nodes.get_mut(p)
        {
            prev_node.next = next;
        }
        if let Some(n) = next
            && let Some(Some(next_node)) = self.nodes.get_mut(n)
        {
            next_node.prev = prev;
        }
        if self.tail == Some(idx) {
            self.tail = prev;
        }
        let old_head = self.head;
        if let Some(Some(node)) = self.nodes.get_mut(idx) {
            node.prev = None;
            node.next = old_head;
        }
        if let Some(head_idx) = old_head
            && let Some(Some(head_node)) = self.nodes.get_mut(head_idx)
        {
            head_node.prev = Some(idx);
        }
        self.head = Some(idx);
    }

    fn remove_slot(&mut self, idx: usize) {
        let Some(node) = self.nodes.get_mut(idx).and_then(Option::take) else {
            return;
        };
        if let Some(p) = node.prev
            && let Some(Some(prev_node)) = self.nodes.get_mut(p)
        {
            prev_node.next = node.next;
        } else {
            self.head = node.next;
        }
        if let Some(n) = node.next
            && let Some(Some(next_node)) = self.nodes.get_mut(n)
        {
            next_node.prev = node.prev;
        } else {
            self.tail = node.prev;
        }
        self.map.remove(&node.key);
        self.total_bytes = self.total_bytes.saturating_sub(node.bytes);
        self.free.push(idx);
    }

    fn evict_tail(&mut self) -> bool {
        let Some(idx) = self.tail else {
            return false;
        };
        self.remove_slot(idx);
        true
    }
}

pub(crate) struct FontCache<F>(Lru<FontKey, Rc<F>>);

impl<F> FontCache<F> {
    pub(crate) fn new(max_fonts: usize) -> Self {
        Self(Lru::new(max_fonts, max_fonts))
    }

    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(crate) fn get_or_try_insert<E>(
        &mut self,
        font: Font,
        create: impl FnOnce() -> Result<F, E>,
    ) -> Result<Rc<F>, E> {
        let key = FontKey::from_font(font);
        if let Some(existing) = self.0.get_by(&key) {
            return Ok(Rc::clone(existing));
        }
        let created = Rc::new(create()?);
        self.0.insert(key, Rc::clone(&created), 1);
        Ok(created)
    }
}

pub(crate) struct LineCache<L>(Lru<LineKey, Rc<L>>);

impl<L> LineCache<L> {
    pub(crate) fn new(max_lines: usize, max_bytes: usize) -> Self {
        Self(Lru::new(max_lines, max_bytes))
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    #[cfg(test)]
    pub(crate) fn total_bytes(&self) -> usize {
        self.0.total_bytes()
    }

    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(crate) fn get(&mut self, font: Font, text: &str) -> Option<Rc<L>> {
        let lookup = BorrowedLineKey(font.face(), font.pt().to_bits(), text);
        self.0.get_by(&lookup as &dyn LineLookup).map(Rc::clone)
    }

    pub(crate) fn insert(&mut self, font: Font, text: &str, line: Rc<L>) -> bool {
        let key = LineKey::new(font, text);
        self.0.insert(key, line, text.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys_font(pt: f64) -> Font {
        Font::new(Face::System, pt).unwrap()
    }

    #[test]
    fn line_cache_evicts_least_recently_used_at_512_limit() {
        let mut cache: LineCache<usize> = LineCache::new(MAX_CACHE_LINES, MAX_CACHE_BYTES);
        let font = sys_font(13.0);
        for i in 0..MAX_CACHE_LINES {
            let text = format!("line-{i}");
            assert!(cache.insert(font, &text, Rc::new(i)));
        }
        assert_eq!(cache.len(), MAX_CACHE_LINES);
        assert_eq!(cache.get(font, "line-0").as_deref(), Some(&0));

        assert!(cache.insert(font, "line-512", Rc::new(512)));
        assert_eq!(cache.len(), MAX_CACHE_LINES);
        assert_eq!(cache.get(font, "line-0").as_deref(), Some(&0));
        assert!(cache.get(font, "line-1").is_none());
        assert_eq!(cache.get(font, "line-512").as_deref(), Some(&512));
    }

    #[test]
    fn line_cache_evicts_least_recently_used_at_4mib_byte_limit() {
        let mut cache: LineCache<usize> = LineCache::new(MAX_CACHE_LINES, MAX_CACHE_BYTES);
        let font = sys_font(13.0);
        let block = 65_536usize;
        for i in 0..64 {
            let mut text = format!("{i:04}");
            text.push_str(&"a".repeat(block - text.len()));
            assert_eq!(text.len(), block);
            assert!(cache.insert(font, &text, Rc::new(i)));
        }
        assert_eq!(cache.len(), 64);
        assert_eq!(cache.total_bytes(), MAX_CACHE_BYTES);

        let mut first = String::from("0000");
        first.push_str(&"a".repeat(block - first.len()));
        assert_eq!(cache.get(font, &first).as_deref(), Some(&0));

        assert!(cache.insert(font, "x", Rc::new(999)));
        assert_eq!(cache.len(), 64);
        assert_eq!(cache.total_bytes(), MAX_CACHE_BYTES - block + 1);
        assert_eq!(cache.get(font, &first).as_deref(), Some(&0));

        let mut second = String::from("0001");
        second.push_str(&"a".repeat(block - second.len()));
        assert!(cache.get(font, &second).is_none());
        assert_eq!(cache.get(font, "x").as_deref(), Some(&999));
    }

    #[test]
    fn line_cache_distinguishes_face_size_and_text_and_handles_edge_sizes() {
        let mut cache: LineCache<u32> = LineCache::new(4, 16);
        let f_sys = Font::new(Face::System, 13.0).unwrap();
        let f_emp = Font::new(Face::Emphasis, 13.0).unwrap();
        let f_mono = Font::new(Face::Mono, 13.0).unwrap();
        let f_big = Font::new(Face::System, 14.0).unwrap();

        assert!(cache.insert(f_sys, "abcd", Rc::new(1)));
        assert!(cache.insert(f_emp, "abcd", Rc::new(2)));
        assert!(cache.insert(f_mono, "abcd", Rc::new(3)));
        assert!(cache.insert(f_big, "abcd", Rc::new(4)));
        assert_eq!(cache.total_bytes(), 16);
        assert_eq!(cache.get(f_sys, "abcd").as_deref(), Some(&1));
        assert_eq!(cache.get(f_emp, "abcd").as_deref(), Some(&2));
        assert_eq!(cache.get(f_mono, "abcd").as_deref(), Some(&3));
        assert_eq!(cache.get(f_big, "abcd").as_deref(), Some(&4));

        assert!(cache.insert(f_sys, "0123456789ab", Rc::new(5)));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.total_bytes(), 16);
        assert!(cache.get(f_sys, "abcd").is_none());
        assert!(cache.get(f_emp, "abcd").is_none());
        assert!(cache.get(f_mono, "abcd").is_none());
        assert_eq!(cache.get(f_big, "abcd").as_deref(), Some(&4));
        assert_eq!(cache.get(f_sys, "0123456789ab").as_deref(), Some(&5));

        assert!(!cache.insert(f_sys, "0123456789abcdef0", Rc::new(6)));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.total_bytes(), 16);

        assert!(cache.insert(f_sys, "", Rc::new(7)));
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.total_bytes(), 16);
        assert_eq!(cache.get(f_sys, "").as_deref(), Some(&7));

        cache.clear();
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.total_bytes(), 0);
        assert!(cache.get(f_sys, "").is_none());
    }

    #[test]
    fn font_cache_evicts_and_skips_failed_insertions() {
        let mut cache: FontCache<u32> = FontCache::new(2);
        let f1 = sys_font(12.0);
        let f2 = sys_font(14.0);
        let f3 = sys_font(16.0);
        let mut calls = 0u32;

        let err: Result<Rc<u32>, &str> = cache.get_or_try_insert(f1, || Err("boom"));
        assert_eq!(err, Err("boom"));

        let v1 = cache
            .get_or_try_insert(f1, || {
                calls += 1;
                Ok::<_, &str>(calls)
            })
            .unwrap();
        assert_eq!(*v1, 1);
        let v1_again = cache
            .get_or_try_insert(f1, || {
                calls += 1;
                Ok::<_, &str>(calls)
            })
            .unwrap();
        assert_eq!(*v1_again, 1);
        assert_eq!(calls, 1);

        let _ = cache
            .get_or_try_insert(f2, || {
                calls += 1;
                Ok::<_, &str>(calls)
            })
            .unwrap();
        let _ = cache.get_or_try_insert(f1, || Ok::<_, &str>(99)).unwrap();
        let _ = cache
            .get_or_try_insert(f3, || {
                calls += 1;
                Ok::<_, &str>(calls)
            })
            .unwrap();
        assert_eq!(calls, 3);

        let v1_still = cache
            .get_or_try_insert(f1, || {
                calls += 1;
                Ok::<_, &str>(calls)
            })
            .unwrap();
        assert_eq!(*v1_still, 1);
        let v2_recreated = cache
            .get_or_try_insert(f2, || {
                calls += 1;
                Ok::<_, &str>(calls)
            })
            .unwrap();
        assert_eq!(*v2_recreated, 4);
    }
}
