//! Events and snapshots: what they must satisfy to save, and their panels.

mod fields;
mod instrument;
mod instrument_edit;
mod panel;
mod programmer;
mod references;
mod snapshot;
mod variants;

pub use instrument_edit::{dependency_rows, instrument_kind};
pub use panel::{EVENT_DATA_TYPE, event_template};
pub use snapshot::{SNAPSHOT_DATA_TYPE, snapshot_template};

#[cfg(test)]
#[path = "../tests/event.rs"]
mod tests;
