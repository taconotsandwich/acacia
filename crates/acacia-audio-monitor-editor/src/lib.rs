#![forbid(unsafe_code)]

#[cfg(feature = "shell")]
pub mod live;
#[cfg(feature = "shell")]
pub mod remote;

#[cfg(all(feature = "shell", any(test, feature = "benchmarks")))]
#[doc(hidden)]
pub mod workloads;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {}
