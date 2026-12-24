//! Host tests for `acacia-net-editor`.

mod linkage;
#[cfg(unix)]
mod live_play;
mod play_plans;
#[cfg(feature = "shell")]
mod window;
