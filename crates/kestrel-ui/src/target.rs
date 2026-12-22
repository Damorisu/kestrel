use crate::{Error, Event, Id, Point, PointerButton, PointerKind, Rect, Result};
use std::collections::HashSet;

const MAX_TARGETS: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub id: Id,
    pub area: Rect,
    pub clip: Rect,
    pub enabled: bool,
    pub focusable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Targets(Vec<Target>);

impl Targets {
    pub fn new(targets: &[Target]) -> Result<Self> {
        if targets.len() > MAX_TARGETS {
            return Err(Error::Limit("targets"));
        }
        let mut ids = HashSet::new();
        if targets.iter().any(|target| !ids.insert(target.id)) {
            return Err(Error::Invalid("duplicate target id"));
        }
        Ok(Self(targets.to_vec()))
    }

    pub fn hit(&self, point: Point) -> Option<Id> {
        self.0
            .iter()
            .rev()
            .find(|t| t.enabled && t.clip.contains(point) && t.area.contains(point))
            .map(|t| t.id)
    }

    pub fn step(&self, current: Option<Id>, reverse: bool) -> Option<Id> {
        let start = current
            .and_then(|id| self.position(id))
            .map_or(0, |index| index + usize::from(!reverse));
        let (before, after) = self.0.split_at(start);
        let open = |t: &&Target| t.enabled && t.focusable && t.area.w() > 0.0 && t.area.h() > 0.0;
        if reverse {
            before.iter().rev().chain(after.iter().rev()).find(open)
        } else {
            after.iter().chain(before).find(open)
        }
        .map(|t| t.id)
    }

    fn position(&self, id: Id) -> Option<usize> {
        self.0.iter().position(|t| t.id == id)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capture(Option<(Id, PointerButton)>);

impl Capture {
    pub fn route(&mut self, targets: &Targets, event: &Event) -> Option<Id> {
        self.0 = self.0.filter(|(id, _)| targets.position(*id).is_some());
        let held = self.0.map(|(id, _)| id);
        match event {
            Event::Pointer(pointer) => {
                let hit = || targets.hit(pointer.position());
                let owned = self.0.is_none_or(|(_, b)| pointer.button() == Some(b));
                match pointer.kind() {
                    PointerKind::Move => held.or_else(hit),
                    PointerKind::Drag => held,
                    PointerKind::Down | PointerKind::Up if !owned => held,
                    PointerKind::Down => {
                        self.0 = hit().zip(pointer.button());
                        self.0.map(|(id, _)| id)
                    }
                    PointerKind::Up | PointerKind::Cancel => {
                        self.0 = None;
                        held
                    }
                }
            }
            Event::Focus(false) => {
                self.0 = None;
                held
            }
            Event::Wheel(wheel) => targets.hit(wheel.position()),
            _ => None,
        }
    }
}
