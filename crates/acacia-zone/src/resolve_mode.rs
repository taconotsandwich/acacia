use serde::{Deserialize, Serialize};

/// How the zones covering a point combine for one override type.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ZoneResolveMode {
    Ordered,
    Normalized,
}
