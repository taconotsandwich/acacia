//! The simulated link a person asks for: three fields, the common links that
//! fill them, and what the games refused.

use std::str::FromStr;

use acacia_net::inspection::{NetInspectionCommand, NetLinkConditionsSnapshot};

/// One condition of the link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LinkField {
    Latency,
    Jitter,
    Loss,
}

impl LinkField {
    pub(super) const ALL: [Self; 3] = [Self::Latency, Self::Jitter, Self::Loss];

    /// The launch key that sets the condition, which a game names when it
    /// refuses a value.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Latency => "net.sim.latency",
            Self::Jitter => "net.sim.jitter",
            Self::Loss => "net.sim.loss",
        }
    }

    /// The values the launch key takes.
    pub(super) fn form(self) -> &'static str {
        match self {
            Self::Latency | Self::Jitter => "a whole number of milliseconds from 0 to 10000",
            Self::Loss => "a percentage from 0 to below 100",
        }
    }
}

/// A link to pick by name.
#[derive(Debug)]
pub(super) struct CommonLink {
    pub(super) name: &'static str,
    pub(super) conditions: NetLinkConditionsSnapshot,
}

/// A game applies its conditions to what it sends and to what it receives, so
/// these are the latencies of one way.
pub(super) const COMMON_LINKS: [CommonLink; 5] = [
    common("Off", 0, 0, 0.0),
    common("LAN", 1, 0, 0.0),
    common("Good Wi-Fi", 10, 5, 0.5),
    common("Mobile", 50, 20, 2.0),
    common("Bad", 150, 50, 10.0),
];

const fn common(name: &'static str, latency_ms: u32, jitter_ms: u32, loss_percent: f32) -> CommonLink {
    CommonLink {
        name,
        conditions: NetLinkConditionsSnapshot {
            latency_ms,
            jitter_ms,
            loss_percent,
        },
    }
}

/// The numbers of `conditions`, or that nothing is simulated.
pub(super) fn describe(conditions: &NetLinkConditionsSnapshot) -> String {
    if *conditions == NetLinkConditionsSnapshot::default() {
        return "not simulated".to_owned();
    }
    let NetLinkConditionsSnapshot {
        latency_ms,
        jitter_ms,
        loss_percent,
    } = conditions;
    format!("{latency_ms} ms ± {jitter_ms} ms, {loss_percent} % loss")
}

/// The text of one field and why it was refused.
#[derive(Clone, Debug, Default, PartialEq)]
struct Entry {
    text: String,
    refusal: Option<String>,
}

/// What a person typed into the fields. An empty field leaves its condition as
/// the game has it.
#[derive(Debug, Default)]
pub(super) struct LinkForm {
    entries: [Entry; LinkField::ALL.len()],
}

impl LinkForm {
    pub(super) fn text(&self, field: LinkField) -> &str {
        &self.entries[field as usize].text
    }

    pub(super) fn refusal(&self, field: LinkField) -> Option<&str> {
        self.entries[field as usize].refusal.as_deref()
    }

    pub(super) fn set_text(&mut self, field: LinkField, text: String) {
        self.entries[field as usize].text = text;
    }

    pub(super) fn fill(&mut self, conditions: &NetLinkConditionsSnapshot) {
        self.set_text(LinkField::Latency, conditions.latency_ms.to_string());
        self.set_text(LinkField::Jitter, conditions.jitter_ms.to_string());
        self.set_text(LinkField::Loss, conditions.loss_percent.to_string());
    }

    pub(super) fn clear_refusals(&mut self) {
        for entry in &mut self.entries {
            entry.refusal = None;
        }
    }

    /// The command the fields stand for, unless one holds no number. The limits
    /// are left to the game, which has the last word on them.
    pub(super) fn command(&mut self) -> Option<NetInspectionCommand> {
        self.clear_refusals();
        let command = NetInspectionCommand::SetLinkConditions {
            latency_ms: self.number(LinkField::Latency),
            jitter_ms: self.number(LinkField::Jitter),
            loss_percent: self.number(LinkField::Loss),
        };
        self.entries
            .iter()
            .all(|entry| entry.refusal.is_none())
            .then_some(command)
    }

    fn number<T: FromStr>(&mut self, field: LinkField) -> Option<T> {
        let entry = &mut self.entries[field as usize];
        let text = entry.text.trim();
        if text.is_empty() {
            return None;
        }
        let number = text.parse().ok();
        if number.is_none() {
            entry.refusal = Some(format!("`{text}` is not {}", field.form()));
        }
        number
    }

    /// Put the reason a game gave beside the field whose launch key it names,
    /// and return what of it is about the value.
    pub(super) fn refuse(&mut self, reason: &str) -> String {
        for field in LinkField::ALL {
            if let Some(at) = reason.find(&format!("`{}`", field.key())) {
                let about_value = reason[at..].to_owned();
                self.entries[field as usize].refusal = Some(about_value.clone());
                return about_value;
            }
        }
        reason.to_owned()
    }
}

#[cfg(test)]
#[path = "../tests/network/link.rs"]
mod tests;
