mod demo;
mod feed;

pub(crate) use demo::demo;
pub(crate) use feed::Feed;

use crate::note::Cited;
use kestrel_base::id::Id as Key;
use kestrel_edit::Editor;
use kestrel_proto::{Condition, Deed, End, Judge};
use kestrel_ui::{Id, Role};
use std::cell::RefCell;

pub(crate) struct Talk {
    pub(crate) agent: Option<Key>,
    pub(crate) space: Key,
    pub(crate) feed: RefCell<Feed>,
    pub(crate) composer: Editor,
    pub(crate) sending: Option<String>,
    pub(crate) cited: Vec<Cited>,
    pub(crate) read: Option<(u64, u64)>,
}

const MAX_QUOTED: usize = 10 << 10;

impl Talk {
    pub(crate) fn new(
        agent: Option<Key>,
        space: Key,
        folder: &str,
        composer: Id,
    ) -> kestrel_ui::Result<Self> {
        Ok(Self {
            agent,
            space,
            feed: RefCell::new(Feed::within(folder)),
            composer: Editor::new(composer, String::new())?.snug(),
            sending: None,
            cited: Vec::new(),
            read: None,
        })
    }

    pub(crate) fn is_blank(&self) -> bool {
        self.sending.is_none() && self.composer.text().trim().is_empty()
    }

    pub(crate) fn cite(&mut self, name: &str) -> kestrel_ui::Result<()> {
        let at = self.composer.selection();
        let text = self.composer.text();
        let before = text.get(..at.start).unwrap_or_default();
        let after = text.get(at.end..).unwrap_or_default();
        let gap = |beside: Option<char>| match beside {
            Some(c) if !c.is_whitespace() => " ",
            _ => "",
        };
        let (left, right) = (gap(before.chars().next_back()), gap(after.chars().next()));
        let right = if after.is_empty() { " " } else { right };
        let link = format!("{left}[[{name}]]{right}");
        let end = at.start + link.len();
        self.composer.replace(at, &link)?;
        self.composer.show(end)
    }

    pub(crate) fn quote(&mut self, name: &str, text: &str) -> kestrel_ui::Result<()> {
        let end = text.floor_char_boundary(MAX_QUOTED);
        let text = text.get(..end).unwrap_or_default().trim();
        let quoted = text.lines().map(|line| format!("> {line}\n"));
        let before = self.composer.text();
        let gap = if before.trim().is_empty() { "" } else { "\n" };
        let added = format!("{gap}{name}의 답:\n\n{}\n", quoted.collect::<String>());
        let end = before.len();
        self.composer.replace(end..end, &added)?;
        self.composer.show(end + added.len())
    }

    pub(crate) fn hand_over(&mut self) -> kestrel_ui::Result<()> {
        self.sending = Some(self.composer.text().to_owned());
        self.composer.reload("")
    }

    pub(crate) fn take_back(&mut self) -> kestrel_ui::Result<()> {
        let Some(text) = self.sending.take() else {
            return Ok(());
        };
        if self.composer.text().is_empty() {
            self.composer.reload(&text)?;
            return self.composer.show(text.len());
        }
        let before = self.composer.replace(0..0, &format!("{text}\n"));
        before.or_else(|_| {
            let written = 0..self.composer.text().len();
            self.composer.replace(written, &text)
        })
    }
}

pub(crate) const fn state(condition: Condition) -> (&'static str, Role) {
    match condition {
        Condition::Waiting => ("기다리는 중", Role::Muted),
        Condition::Starting => ("시작하는 중", Role::Muted),
        Condition::Working => ("일하는 중", Role::Focus),
        Condition::Resting => ("쉬는 중", Role::Muted),
        Condition::Stopped => ("멈춤", Role::Muted),
        Condition::Failed => ("실패", Role::Danger),
    }
}

pub(crate) const fn judged(allowed: bool, judge: Judge) -> &'static str {
    match judge {
        _ if allowed => "허용함",
        Judge::Person => "거부함",
        Judge::Time => "답이 없어 거부함",
        Judge::Rule => "묻지 않고 거부함",
        Judge::End => "멈추며 거부함",
    }
}

pub(crate) const fn ended(end: End) -> &'static str {
    match end {
        End::Done => "마침",
        End::Stopped => "멈춤",
        End::Failed => "끝내지 못함",
    }
}

pub(crate) const fn deed(deed: Deed) -> &'static str {
    match deed {
        Deed::Run => "실행",
        Deed::Read => "읽기",
        Deed::Search => "찾기",
        Deed::Write => "변경",
        Deed::Fetch => "가져오기",
        Deed::Other => "도구",
    }
}

pub(crate) fn length(milliseconds: u64) -> String {
    let seconds = milliseconds / 1_000;
    match (seconds / 3_600, seconds / 60 % 60, seconds % 60) {
        (0, 0, seconds) => format!("{seconds}초"),
        (0, minutes, seconds) => format!("{minutes}분 {seconds}초"),
        (hours, minutes, _) => format!("{hours}시간 {minutes}분"),
    }
}

pub(crate) fn counted(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
