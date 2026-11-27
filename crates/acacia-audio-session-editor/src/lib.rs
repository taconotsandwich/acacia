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
#[cfg(all(feature = "shell", any(test, feature = "benchmarks")))]
#[doc(hidden)]
pub mod workloads;
