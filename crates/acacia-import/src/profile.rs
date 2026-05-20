//! Re-export of the platform-profile types from `acacia-asset`. They live
//! in `acacia-asset` because `ImportContext` (in `acacia-asset`) needs to
//! carry one. This module is preserved as a re-export so existing
//! `crate::profile::PlatformProfile` import sites keep working.

pub use acacia_asset::profile::{PlatformProfile, TextureFormatOverride};
