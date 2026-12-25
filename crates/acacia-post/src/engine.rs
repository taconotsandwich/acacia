//! Engine-facing write helpers for `acacia-post`'s world types, so the C ABI
//! applies a script's write the way the Rust setter does.

use crate::anti_aliasing::{AntiAliasing, AntiAliasingMode};

pub fn apply_set_anti_aliasing_mode(target: &mut AntiAliasing, mode: Option<AntiAliasingMode>) {
    crate::anti_aliasing::set_anti_aliasing_mode(target, mode);
}
