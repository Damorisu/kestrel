use kestrel_ui::{Areas, DisplayList, Rect};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

const PAUSE: Duration = Duration::from_millis(100);
const UNSEEN_PAUSE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Screen {
    shown: Option<Rc<DisplayList>>,
    drawn: Option<Rc<DisplayList>>,
    asked: Areas,
    owed: bool,
    refreshed: Option<Instant>,
}

impl Screen {
    pub(super) fn show(&mut self, list: DisplayList) -> Areas {
        let whole = list.size().rect();
        let shown = self.shown.as_ref();
        let areas = shown.map_or_else(|| whole.into(), |shown| list.changes(shown));
        self.shown = Some(Rc::new(list));
        self.owed = false;
        areas
    }

    pub(super) fn ask(&mut self, area: Rect) {
        self.asked.add(area);
    }

    pub(super) fn answer(&mut self, dirty: Rect, whole: Rect) -> Areas {
        let asked = std::mem::take(&mut self.asked);
        if dirty != whole && asked.around() == Some(dirty) && asked.is_sparse() {
            asked
        } else {
            dirty.into()
        }
    }

    pub(super) fn shown(&self) -> Option<Rc<DisplayList>> {
        self.shown.clone()
    }

    pub(super) fn settle(&mut self, list: Rc<DisplayList>) {
        self.drawn = Some(Rc::clone(&list));
        self.shown = Some(list);
    }

    pub(super) fn fall_back(&mut self) -> Option<Rc<DisplayList>> {
        self.shown.clone_from(&self.drawn);
        self.shown()
    }

    pub(super) fn forget(&mut self) {
        self.shown = None;
    }

    pub(super) fn hurry(&mut self) {
        self.refreshed = None;
    }

    pub(super) fn is_due(&mut self, changed: bool, now: Instant) -> bool {
        self.owed |= changed;
        let is_due = self.wait(now).is_some_and(|wait| wait.is_zero());
        if is_due {
            self.refreshed = Some(now);
        }
        is_due
    }

    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        let pause = if self.asked.list().is_empty() {
            PAUSE
        } else {
            UNSEEN_PAUSE
        };
        let until = self.refreshed.map_or(now, |refreshed| refreshed + pause);
        self.owed.then(|| until.saturating_duration_since(now))
    }
}
