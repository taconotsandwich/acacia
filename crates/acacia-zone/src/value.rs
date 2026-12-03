use serde::{Deserialize, Serialize};

/// One parameter of a zone override: whether the zone sets it, and the value
/// it sets. Only parameters with `overrides` set take part in evaluation.
///
/// A profile document stores it as `{ overrides = .., value = .. }`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneValue<T> {
    pub overrides: bool,
    pub value: T,
}

impl<T> ZoneValue<T> {
    /// A parameter the zone leaves alone; `value` is what an editor shows.
    pub const fn inherit(value: T) -> Self {
        Self {
            overrides: false,
            value,
        }
    }

    /// A parameter the zone sets to `value`.
    pub const fn set(value: T) -> Self {
        Self { overrides: true, value }
    }
}

/// How a parameter moves from the running value toward a zone's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneBlend {
    /// Interpolate by the zone's blend factor.
    Lerp,
    /// Take the zone's value once its blend factor reaches 0.5.
    Step,
}
