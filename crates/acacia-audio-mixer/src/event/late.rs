use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioTransitionLatePolicy {
    /// Keep the source playing until destination data and voice capacity are
    /// available, then crossfade both groups for the full authored duration.
    #[default]
    WaitForReady = 0,
    /// Begin the outgoing fade on the scheduled boundary even if destination
    /// data or capacity is late. The destination starts once ready, so lateness
    /// can leave a silent gap. Live seeks fade out before the jump instead.
    KeepDeadline = 1,
}
