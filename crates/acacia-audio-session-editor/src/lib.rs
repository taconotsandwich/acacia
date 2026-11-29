#[cfg(feature = "shell")]
pub mod catalog;
#[cfg(feature = "shell")]
pub mod document;
#[cfg(feature = "shell")]
pub mod live;
#[cfg(feature = "shell")]
pub mod output;
#[cfg(feature = "runtime")]
mod play;
#[cfg(feature = "tweening")]
mod tween_preview;
#[cfg(all(feature = "shell", any(test, feature = "benchmarks")))]
#[doc(hidden)]
pub mod workloads;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    play::register(_registry);
}
