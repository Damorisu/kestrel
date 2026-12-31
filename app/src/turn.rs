use kestrel_proto::{Agent, Ask, Condition};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Turn {
    Asks,
    Failed,
    Spent,
    Done,
}

impl Turn {
    pub(crate) fn of(before: &Agent, agent: &Agent) -> Option<Self> {
        let is_new = |ask: &Ask| before.asks.iter().all(|old| old.id != ask.id);
        if agent.asks.iter().any(is_new) {
            return Some(Self::Asks);
        }
        if !before.condition.is_busy() || agent.condition.is_busy() {
            return None;
        }
        match agent.condition {
            Condition::Failed => Some(Self::Failed),
            _ if agent.is_spent() => Some(Self::Spent),
            Condition::Stopped => None,
            _ => Some(Self::Done),
        }
    }

    pub(crate) const fn told(self) -> &'static str {
        match self {
            Self::Asks => "허용을 기다립니다",
            Self::Failed => "일을 끝내지 못했습니다",
            Self::Spent => "토큰 상한에 닿아 멈췄습니다",
            Self::Done => "일을 마쳤습니다",
        }
    }
}
