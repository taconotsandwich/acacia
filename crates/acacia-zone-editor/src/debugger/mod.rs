//! Zone query debugging model, session fallback evaluator, and shell window.

#[cfg(any(feature = "host", feature = "runtime"))]
pub mod report;
#[cfg(feature = "host")]
pub mod session;
#[cfg(feature = "shell")]
pub mod window;
