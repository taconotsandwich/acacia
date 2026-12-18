//! The setting schema: typed, named fields with defaults, ranges and blend
//! rules, and the blocks of overridable values that follow a schema. Zone
//! overrides, renderer feature settings and quality overrides all describe
//! themselves with it.

mod block;
mod error;
mod schema;
mod value;

pub use block::SettingBlock;
pub use error::{SettingError, SettingErrorCode};
pub use schema::{SettingEnumValue, SettingField, SettingRange, SettingSchema};
pub use value::{SettingBlend, SettingOverride, SettingValue, SettingValueKind};

#[cfg(test)]
#[path = "tests/setting/mod.rs"]
mod tests;
