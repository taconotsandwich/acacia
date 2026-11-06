mod draw;
pub use draw::{DebugDrawBuffer, DebugLine, acacia_debug_draw_line};

mod log;
pub use log::{acacia_debug_log, init_log_collector, set_current_frame};

#[cfg(test)]
#[path = "../tests/ffi/debug/mod.rs"]
mod tests;
