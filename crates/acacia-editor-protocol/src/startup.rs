//! The editor's single startup verdict, shared with its launcher.

const PREFIX: &str = "ACACIA_EDITOR_READY";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupStatus {
    Ready,
    Failed(String),
}

impl StartupStatus {
    pub fn to_line(&self) -> String {
        match self {
            Self::Ready => format!("{PREFIX} ok"),
            Self::Failed(reason) => {
                let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
                let reason = if reason.is_empty() {
                    "unknown error"
                } else {
                    &reason
                };
                format!("{PREFIX} failed {reason}")
            }
        }
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let (prefix, verdict) = line.trim().split_once(char::is_whitespace)?;
        if prefix != PREFIX {
            return None;
        }
        let verdict = verdict.trim();
        let (kind, reason) = verdict
            .split_once(char::is_whitespace)
            .unwrap_or((verdict, ""));
        match kind {
            "ok" if reason.trim().is_empty() => Some(Self::Ready),
            "failed" => Some(Self::Failed(match reason.trim() {
                "" => "the editor reported no reason".to_owned(),
                reason => reason.to_owned(),
            })),
            _ => None,
        }
    }
}

/// Recovery may open a window after the project failed. The first verdict is
/// authoritative; later frontend success cannot turn that failure into ready.
#[derive(Default)]
pub struct StartupReport {
    reported: bool,
}

impl StartupReport {
    pub fn record(&mut self, status: StartupStatus) -> Option<String> {
        if std::mem::replace(&mut self.reported, true) {
            return None;
        }
        Some(status.to_line())
    }
}

#[cfg(test)]
#[path = "tests/startup/mod.rs"]
mod tests;
