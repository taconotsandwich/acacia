use serde::{Deserialize, Serialize};

/// How a hot-reload pass updates live managed script instances.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum ScriptReloadMode {
    /// Method-body-only changes applied via metadata/IL deltas.
    Patch = 0,
    /// Structural changes requiring a serialize-unload-load-restore cycle.
    Full = 1,
}

impl ScriptReloadMode {
    /// Parse a reload mode from its managed FFI return code (`0` or `1`).
    pub const fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Patch),
            1 => Some(Self::Full),
            _ => None,
        }
    }
}
