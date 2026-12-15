//! FFI entry points for the per-script command overlay.
//!
//! The batched dispatch loop lives on the managed side (one crossing per
//! phase), but the deferred-command overlay that isolates each script's
//! structural requests is native state in
//! [`acacia_scripting_core::script_commands`]. The managed batch loop brackets
//! every script callback with these exports so a script that throws cannot
//! leak half-applied commands into its siblings' overlays — exactly the
//! bracketing the old per-script native loops performed.
//!
//! These are cheap forward (managed -> native) calls; the expensive reverse
//! crossings are the ones the batch removed.

use acacia_scripting_core::script_commands;

/// Begin a per-script command overlay. Must be balanced with
/// [`acacia_script_overlay_end`] by the managed batch loop around each script
/// callback while a batched crossing is in progress.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_overlay_begin() {
    acacia_scripting_core::abi::guard(|| {
        script_commands::begin_script_overlay();
    })
}

/// End the current per-script command overlay, committing its commands to the
/// deferred frame queue.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_overlay_end() {
    acacia_scripting_core::abi::guard(|| {
        script_commands::end_script_overlay();
    })
}
