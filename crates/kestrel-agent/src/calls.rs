use crate::value::{Part, Print, print};
use crate::{Heard, MAX_CALLS, Unfit};
use kestrel_proto::{Ask, MAX_ASKS};
use std::collections::BTreeMap;

const LIMIT: usize = 64 << 20;
const OVERHEAD: usize = 512;
const FULL: Unfit = Unfit("호출과 요청의 번호와 글이 한도인 64 MiB를 넘었습니다");

pub(super) trait Retained {
    fn bytes(&self) -> usize;
}

pub(super) fn share(id: &str) -> usize {
    id.len() + OVERHEAD
}

#[derive(Default)]
pub(super) struct Seen<T = ()> {
    ids: BTreeMap<String, T>,
    bytes: usize,
}

impl<T> Seen<T> {
    pub fn has(&self, id: &str) -> bool {
        self.ids.contains_key(id)
    }

    pub fn add(&mut self, id: String, left: T) {
        self.bytes += share(&id);
        self.ids.insert(id, left);
    }

    pub fn check(&self, more: usize) -> Result<(), Unfit> {
        let fits = self.bytes.saturating_add(more) <= LIMIT;
        fits.then_some(()).ok_or(FULL)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Consent {
    #[default]
    Unasked,
    Withheld,
    Given,
}

#[derive(Default)]
struct Told {
    consent: Consent,
    parts: Vec<(&'static str, Print)>,
}

impl Told {
    fn fits(&mut self, parts: &[Part]) -> bool {
        parts.iter().all(|(key, value)| {
            let now = print(value);
            if let Some((_, first)) = self.parts.iter().find(|(told, _)| told == key) {
                return *first == now;
            }
            self.parts.push((key, now));
            true
        })
    }
}

struct Open<D, H> {
    data: D,
    size: usize,
    told: Told,
    asks: BTreeMap<u64, (H, bool)>,
}

pub(super) struct Calls<D, H> {
    next: u64,
    open: BTreeMap<String, Open<D, H>>,
    size: usize,
    closed: Seen<Told>,
}

impl<D: Retained, H> Calls<D, H> {
    pub fn new(next: u64) -> Self {
        Self {
            next,
            open: BTreeMap::new(),
            size: 0,
            closed: Seen::default(),
        }
    }

    pub fn known(&self, id: &str) -> bool {
        self.open.contains_key(id) || self.closed.has(id)
    }

    pub fn get(&self, id: &str) -> Option<&D> {
        self.open.get(id).map(|c| &c.data)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut D> {
        self.open.get_mut(id).map(|c| &mut c.data)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &D, Consent)> {
        self.open
            .iter()
            .map(|(id, c)| (id, &c.data, c.told.consent))
    }

    pub fn edit(&mut self, id: &str, change: impl FnOnce(&mut D)) -> Result<(), Unfit> {
        if let Some(call) = self.open.get_mut(id) {
            change(&mut call.data);
            let size = share(id) + call.data.bytes();
            self.size = self.size - call.size + size;
            call.size = size;
        }
        self.check(0)
    }

    fn check(&self, extra: usize) -> Result<(), Unfit> {
        self.closed.check(self.size.saturating_add(extra))
    }

    fn admit(&self, id: &str, bytes: usize) -> Result<(), Unfit> {
        if id.len() > 256 {
            return Err(Unfit("호출 번호가 한도인 256바이트를 넘었습니다"));
        }
        self.check(share(id) + bytes)
    }

    pub fn open(&mut self, id: &str, data: D) -> Result<(), Unfit> {
        if self.open.len() >= MAX_CALLS {
            return Err(Unfit("열린 호출 수가 한도인 1,000개를 넘었습니다"));
        }
        if self.known(id) {
            return Err(Unfit("이미 쓴 호출 번호입니다"));
        }
        let bytes = data.bytes();
        self.admit(id, bytes)?;
        let size = share(id) + bytes;
        self.size += size;
        let call = Open {
            data,
            size,
            told: Told::default(),
            asks: BTreeMap::new(),
        };
        self.open.insert(id.to_owned(), call);
        Ok(())
    }

    pub fn close(&mut self, id: &str, heard: &mut Vec<Heard>) -> Option<D> {
        let (key, c) = self.open.remove_entry(id)?;
        self.size -= c.size;
        self.closed.add(key, c.told);
        heard.extend(c.asks.into_keys().map(Heard::Withdrawn));
        Some(c.data)
    }

    fn told(&mut self, id: &str) -> Option<&mut Told> {
        match self.open.get_mut(id) {
            Some(call) => Some(&mut call.told),
            None => self.closed.ids.get_mut(id),
        }
    }

    pub fn bind(&mut self, id: &str, part: Part) {
        if let Some(told) = self.told(id) {
            told.parts.retain(|(key, _)| *key != part.0);
            told.fits(&[part]);
        }
    }

    pub fn tell(&mut self, id: &str, parts: &[Part]) -> bool {
        let Some(told) = self.told(id) else {
            return false;
        };
        let same = told.fits(parts);
        if !same {
            told.consent = Consent::Withheld;
        }
        same
    }

    pub fn fits(&mut self, id: &str, parts: &[Part]) -> bool {
        self.open.contains_key(id) && self.tell(id, parts)
    }

    pub fn may_succeed(&mut self, id: &str) -> bool {
        let told = self.told(id);
        told.is_some_and(|told| told.consent == Consent::Given)
    }

    pub fn consent(&self, id: &str) -> Option<Consent> {
        self.open.get(id).map(|c| c.told.consent)
    }

    pub fn pass(&mut self, id: &str) {
        let told = self.told(id);
        if let Some(told) = told.filter(|told| told.consent == Consent::Unasked) {
            told.consent = Consent::Given;
        }
    }

    pub fn withhold(&mut self, id: &str) -> Result<(), Unfit> {
        if !self.known(id) {
            self.admit(id, 0)?;
            self.closed.add(id.to_owned(), Told::default());
        }
        if let Some(told) = self.told(id) {
            told.consent = Consent::Withheld;
        }
        Ok(())
    }

    pub fn is_full(&self) -> bool {
        self.open.values().map(|c| c.asks.len()).sum::<usize>() >= MAX_ASKS
    }

    pub fn hold(
        &mut self,
        id: &str,
        held: H,
        show: impl FnOnce(u64) -> Option<Ask>,
    ) -> Option<Ask> {
        let full = self.is_full();
        let call = self.open.get_mut(id)?;
        call.told.consent = Consent::Withheld;
        let ask = show(self.next).filter(|_| !full)?;
        call.asks.insert(self.next, (held, ask.cut));
        self.next += 1;
        Some(ask)
    }

    pub fn answer(&mut self, ask: u64, allowed: bool) -> Option<(String, H, bool)> {
        self.open.iter_mut().find_map(|(id, c)| {
            let (held, cut) = c.asks.remove(&ask)?;
            let allowed = allowed && !cut;
            c.told.consent = if allowed && c.asks.is_empty() {
                Consent::Given
            } else {
                Consent::Withheld
            };
            Some((id.clone(), held, allowed))
        })
    }

    pub fn withdraw(
        &mut self,
        gone: impl Fn(&H) -> bool,
        reply: impl Fn(H) -> Option<Heard>,
    ) -> Vec<Heard> {
        let mut left = BTreeMap::new();
        for c in self.open.values_mut() {
            left.extend(c.asks.extract_if(.., |_, (h, _)| gone(h)));
        }
        let mut heard = Vec::new();
        for (ask, (h, _)) in left {
            heard.extend(reply(h));
            heard.push(Heard::Withdrawn(ask));
        }
        heard
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Requests;
    use kestrel_json::{Value, to_string};

    fn ask(id: u64) -> Option<Ask> {
        crate::shown(id, 0, kestrel_proto::Deed::Run, "make", "")
    }

    #[test]
    fn pending_limit_spans_calls() {
        let mut calls = Calls::new(1);
        calls.open("a", 0usize).unwrap();
        calls.open("b", 0usize).unwrap();
        for _ in 0..MAX_ASKS {
            calls.hold("a", (), ask).unwrap();
        }
        assert!(calls.hold("b", (), ask).is_none());
        calls.answer(1, false).unwrap();
        calls.hold("b", (), ask).unwrap();
    }

    impl Retained for usize {
        fn bytes(&self) -> usize {
            *self
        }
    }

    #[test]
    fn limits_are_inclusive() {
        let mut calls = Calls::<usize, ()>::new(1);
        let long = "x".repeat(256);
        assert!(calls.open(&long, LIMIT - share(&long) + 1).is_err());
        calls.open(&long, LIMIT - share(&long)).unwrap();
        assert!(calls.open("y", 0).is_err());
        calls.close(&long, &mut Vec::new());
        assert!(calls.open(&"x".repeat(257), 0).is_err());
        let room = LIMIT - share(&long) - share("z");
        assert!(calls.open("z", room + 1).is_err());
        calls.open("z", room).unwrap();
    }

    #[test]
    fn an_edited_call_counts_only_what_it_keeps() {
        let mut calls = Calls::<usize, ()>::new(1);
        let room = LIMIT - share("a");
        calls.open("a", room).unwrap();
        for kept in [room, 0, room] {
            calls.edit("a", |data| *data = kept).unwrap();
            assert_eq!(calls.get("a"), Some(&kept));
        }
        assert_eq!(calls.edit("a", |data| *data += 1), Err(FULL));
        calls.close("a", &mut Vec::new());
        calls.edit("a", |data| *data = LIMIT).unwrap();
        assert_eq!(calls.get("a"), None);
    }

    struct Weighed<'a>(&'a std::cell::Cell<usize>);

    impl Retained for Weighed<'_> {
        fn bytes(&self) -> usize {
            self.0.update(|times| times + 1);
            1
        }
    }

    #[test]
    fn an_open_call_is_weighed_once() {
        let times = std::cell::Cell::new(0);
        let mut calls = Calls::<Weighed, ()>::new(1);
        for n in 0..100 {
            calls.open(&format!("a-{n}"), Weighed(&times)).unwrap();
            calls.withhold(&format!("b-{n}")).unwrap();
        }
        assert_eq!(times.get(), 100);
    }

    #[test]
    fn a_closed_call_is_never_forgotten() {
        let mut calls = Calls::<usize, ()>::new(1);
        for n in 0..MAX_CALLS {
            calls.open(&n.to_string(), 0).unwrap();
        }
        assert!(calls.open("extra", 0).is_err());
        calls.close("2", &mut Vec::new());
        for n in 0..3 * MAX_CALLS {
            let id = format!("more-{n}");
            calls.open(&id, 0).unwrap();
            calls.close(&id, &mut Vec::new());
        }
        for id in ["2", "more-0"] {
            assert!(calls.known(id) && calls.open(id, 0).is_err());
            assert_eq!(calls.hold(id, (), ask), None);
        }
        assert!(calls.get("0").is_some());
    }

    #[test]
    fn closed_calls_count_towards_the_limit() {
        let mut calls = Calls::<usize, ()>::new(1);
        let id = |n: usize| format!("{n:0256}");
        let fits = LIMIT / share(&id(0));
        for n in 0..fits {
            calls.open(&id(n), 0).unwrap();
            calls.close(&id(n), &mut Vec::new());
        }
        assert!(calls.open(&id(fits), 0).is_err());
    }

    #[test]
    fn a_refusal_is_kept_and_counted() {
        let mut calls = Calls::<usize, ()>::new(1);
        let room = LIMIT - share("a") - share("b");
        calls.open("a", room).unwrap();
        assert!(calls.withhold(&"x".repeat(257)).is_err());
        for _ in 0..2 {
            calls.withhold("b").unwrap();
        }
        assert!(calls.known("b") && !calls.may_succeed("b"));
        assert_eq!(calls.withhold("c"), Err(FULL));
        calls.withhold("a").unwrap();
    }

    #[test]
    fn request_numbers_count_towards_the_limit() {
        let mut requests = Requests::default();
        let id = |n: usize| Value::String(format!("{n:0100}"));
        let fits = LIMIT / share(&to_string(&id(0)).unwrap());
        for n in 0..fits {
            requests.note(&id(n)).unwrap();
        }
        assert_eq!(requests.note(&id(fits)), Err(FULL));
    }

    #[test]
    fn closing_withdraws_in_order() {
        let mut calls = Calls::new(7);
        let mut heard = Vec::new();
        for id in ["a", "b"] {
            calls.open(id, 0usize).unwrap();
        }
        for id in ["a", "b", "a", "a"] {
            calls.hold(id, (), ask).unwrap();
        }
        calls.close("a", &mut heard);
        assert_eq!(heard, [7, 9, 10].map(Heard::Withdrawn));
        assert_eq!(calls.hold("a", (), ask), None);
        assert_eq!(calls.answer(8, true), Some(("b".into(), (), true)));
    }
}
