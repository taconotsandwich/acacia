mod draw;
pub use draw::{acacia_debug_draw_line, DebugDrawBuffer, DebugLine, FfiColor};

mod log;
pub use log::{acacia_debug_log, init_log_collector, set_current_frame};

#[cfg(test)]
#[path = "../tests/ffi/debug/mod.rs"]
mod tests;
