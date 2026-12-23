//! [`Debug`], the twin of the managed `Debug`: lines a script writes to the
//! engine log.
//!
//! Managed `Debug.Log` reaches the console collector through the C ABI
//! `acacia_debug_log`; the collector is a static of the image that owns the
//! world, which a plugin's own copy of the code never sees. So the lines go
//! through [`DebugSeam`], whose entry the host fills with its own log path
//! (`acacia_scripting_ffi::ffi::debug::write_script_log`), the one managed
//! logging reaches too.

use acacia_ecs::Entity;

use super::ScriptCtx;

/// A [`Debug::log`] line.
const LEVEL_LOG: u8 = 0;
/// A [`Debug::log_warning`] line.
const LEVEL_WARNING: u8 = 1;
/// A [`Debug::log_error`] line.
const LEVEL_ERROR: u8 = 2;
/// A failed [`Debug::assert`].
const LEVEL_ASSERT: u8 = 4;

/// The category the managed `Debug` members default to.
const GENERAL: &str = "General";

/// Where [`Debug`] lines go: the log path of the image that owns the console
/// collector.
///
/// The entry is a plain Rust `fn` pointer, as the other seams' are, and its
/// arguments are feature-independent.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DebugSeam {
    /// Write one line: the level in the managed wire order (0 log, 1 warning,
    /// 2 error, 4 assert), the message, its category, the calling file and
    /// line, and the node the script runs on.
    log: fn(u8, &str, &str, &str, u32, Entity),
}

impl DebugSeam {
    /// A seam that writes nowhere: what a build without the `assets` feature
    /// defaults to, having no log path of its own.
    pub fn unavailable() -> Self {
        Self {
            log: |_, _, _, _, _, _| {},
        }
    }

    /// The seam for the image that owns the console collector.
    #[cfg(feature = "assets")]
    pub fn local() -> Self {
        Self {
            log: acacia_scripting_ffi::ffi::debug::write_script_log,
        }
    }
}

impl Default for DebugSeam {
    /// [`local`](Self::local) with the `assets` feature, else
    /// [`unavailable`](Self::unavailable).
    fn default() -> Self {
        #[cfg(feature = "assets")]
        {
            Self::local()
        }
        #[cfg(not(feature = "assets"))]
        {
            Self::unavailable()
        }
    }
}

/// Lines a script writes to the engine log, the twin of the managed `Debug`.
///
/// Each line carries the calling file and line, as the managed caller
/// attributes do, and names the node the script runs on. As in a managed
/// build without `ACACIA_DEBUG`, [`log`](Self::log) and
/// [`log_warning`](Self::log_warning) write nothing in a build without debug
/// assertions; errors and failed asserts are always written.
pub struct Debug;

impl Debug {
    /// Log an informational message.
    #[track_caller]
    pub fn log(ctx: &ScriptCtx<'_>, message: &str) {
        if cfg!(debug_assertions) {
            write(ctx, LEVEL_LOG, message, GENERAL);
        }
    }

    /// Log a warning.
    #[track_caller]
    pub fn log_warning(ctx: &ScriptCtx<'_>, message: &str) {
        if cfg!(debug_assertions) {
            write(ctx, LEVEL_WARNING, message, GENERAL);
        }
    }

    /// Log an error.
    #[track_caller]
    pub fn log_error(ctx: &ScriptCtx<'_>, message: &str) {
        write(ctx, LEVEL_ERROR, message, GENERAL);
    }

    /// Log `message` at the assert level, in the `Assert` category, when
    /// `condition` is false.
    #[track_caller]
    pub fn assert(ctx: &ScriptCtx<'_>, condition: bool, message: &str) {
        if !condition {
            write(ctx, LEVEL_ASSERT, message, "Assert");
        }
    }
}

#[track_caller]
fn write(ctx: &ScriptCtx<'_>, level: u8, message: &str, category: &str) {
    let caller = core::panic::Location::caller();
    (ctx.seams().debug().log)(level, message, category, caller.file(), caller.line(), ctx.entity());
}

#[cfg(test)]
#[path = "../tests/ctx/debug.rs"]
mod tests;
