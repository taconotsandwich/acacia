//! Events and snapshots: what they must satisfy to save, and their panels.

mod blend;
mod blend_curve;
mod fields;
mod instrument;
mod instrument_edit;
mod panel;
mod programmer;
mod references;
mod sequence;
mod snapshot;
mod switch;
mod variants;
mod virtualization;

pub use instrument_edit::{dependency_rows, instrument_kind};
pub use panel::{EVENT_DATA_TYPE, event_template};
pub(crate) use references::referenced_asset;
pub use snapshot::{SNAPSHOT_DATA_TYPE, snapshot_template};
pub use switch::{relabel_cases, rename_label};

#[cfg(test)]
#[path = "../tests/event.rs"]
mod tests;
