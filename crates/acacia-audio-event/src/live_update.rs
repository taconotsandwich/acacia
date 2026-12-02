mod edit;
pub use edit::{AudioLiveCaptureHost, AudioLiveContext, AudioLiveEdit, AudioLiveEditResult};

#[cfg(test)]
#[path = "tests/live_update.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "tests/live_update_wire.rs"]
pub(crate) mod wire_tests;
