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
pub use panel::event_template;
pub(crate) use references::{referenced_asset, target_problem};
pub use snapshot::snapshot_template;
pub(crate) use switch::{cases_text, labels_of, parse_cases};
pub use switch::{relabel_cases, rename_label};
pub(crate) use variants::{inherits_text, overrides_text, parse_overrides};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    blend::register_audio_panel(registry);
    instrument::register_audio_panel(registry);
    panel::register_audio_panel(registry);
    panel::register_document_check(registry);
    references::register_document_checks(registry);
    sequence::register_audio_panel(registry);
    snapshot::register_audio_panel(registry);
    snapshot::register_document_check(registry);
    switch::register_audio_panel(registry);
    virtualization::register_audio_panel(registry);
}

#[cfg(test)]
#[path = "../tests/event.rs"]
mod tests;
