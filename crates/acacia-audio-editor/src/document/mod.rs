//! The document host every audio window shares: one [`DocumentSession`] per
//! open source file, a [`DocumentDeck`] that presents it through the panels
//! registered for its data type, and [`document_check!`] registrations that
//! say what a document must satisfy before it saves.
//!
//! `.acaciadata` documents and project settings stay the sources of truth: a
//! session holds their text, and every write goes through the editor's
//! journaled routes, so saves undo, redo and reimport like any other edit.

mod check;
mod curve;
mod deck;
pub mod host;
mod panel;
mod session;
mod source_panel;
mod stage;

pub use check::{
    DOCUMENT_CHECKS, Diagnostic, DocumentCheck, MIXER_SETTINGS_PATH, Severity,
    asset_reference_diagnostics, bus_reference_diagnostics, parse_document, parse_valid,
    project_bus_names,
};
pub(crate) use check::{checked_path, document_check, project_buses};
#[cfg(test)]
pub(crate) use curve::curve_surface;
pub(crate) use curve::{
    CURVE_SHAPES, CurveOutcome, PanelCurve, PanelCurveDomain, parameter_axis, smooth_axis,
};
pub use deck::{CHROME_ACTIONS, DocumentDeck};
pub use host::{FieldEdit, UndoGroup};
pub(crate) use panel::audio_panel;
pub use panel::{AUDIO_PANELS, AudioPanel, PanelHost, PanelRegistration, action_text, panels_for};
pub use session::{DocumentSession, DocumentSource, SyncOutcome, create_asset};
pub use stage::{document_table, merge_document};

#[cfg(test)]
#[path = "../tests/document.rs"]
mod tests;
