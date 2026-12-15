//! The document host every audio window shares: one [`DocumentSession`] per
//! open source file, a [`DocumentDeck`] that presents it through the panels
//! registered for its data type, and [`document_check!`] registrations that
//! say what a document must satisfy before it saves.
//!
//! `.acaciadata` documents and project settings stay the sources of truth: a
//! session holds their text, and every write goes through the editor's
//! journaled routes, so saves undo, redo and reimport like any other edit.

mod check;
mod deck;
mod error;
pub mod host;
mod panel;
mod session;
mod source_panel;
mod stage;

pub use check::{
    Diagnostic, DocumentCheck, MIXER_SETTINGS_PATH, Severity, asset_reference_diagnostics, bus_reference_diagnostics,
    parse_document, parse_valid, project_bus_names,
};
pub use check::{checked_path, project_buses};
pub use deck::{CHROME_ACTIONS, DocumentDeck, HubButtonAction};
pub use error::DocumentError;
pub use host::{FieldEdit, UndoGroup};
pub use panel::{
    AudioPanel, FormAudioPanel, FormInputs, PanelError, PanelHost, PanelRegistration, action_text, form_action,
    panels_for,
};
pub use session::{DocumentSession, DocumentSource, SyncOutcome, create_asset};
pub use stage::{document_table, merge_document};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    source_panel::register(registry);
}

#[cfg(test)]
#[path = "../tests/document.rs"]
mod tests;
