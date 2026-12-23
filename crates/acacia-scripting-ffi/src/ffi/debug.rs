mod log;
pub use log::{acacia_debug_log, init_log_collector, set_current_frame, write_log, write_script_log};

#[cfg(test)]
#[path = "../tests/ffi/debug/mod.rs"]
mod tests;
