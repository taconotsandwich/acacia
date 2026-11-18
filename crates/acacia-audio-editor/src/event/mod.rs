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

pub(crate) use fields::{edit_event, error, fade_text, number, parse_fade, rows, show_part};
pub(crate) use instrument_edit::holds_voices;
pub use instrument_edit::{dependency_rows, instrument_kind};
pub use panel::{EVENT_DATA_TYPE, event_template};
pub(crate) use references::{load_event, names_other_than_event, referenced_asset};
pub use snapshot::{SNAPSHOT_DATA_TYPE, snapshot_template};
pub(crate) use switch::{cases_text, labels_of, parse_cases};
pub use switch::{relabel_cases, rename_label};
pub(crate) use variants::{inherits_text, overrides_text, parse_overrides};

#[cfg(test)]
#[path = "../tests/event.rs"]
mod tests;
