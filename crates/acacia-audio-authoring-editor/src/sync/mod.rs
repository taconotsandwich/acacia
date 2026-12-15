//! What ties an event to the game while it plays: its parameters, the curves they
//! drive, the modulators that move its sound on their own, and what it may play
//! alongside. The Game Syncs window manages the names they share across the project.

mod automation;
mod catalog;
mod concurrency;
mod curve;
mod manager;
mod modulator_form;
mod modulators;
mod names;
mod parameters;

pub use manager::GameSyncWindow;

use acacia_audio::AudioEvent;

use acacia_audio_session_editor::document::{DocumentSession, PanelError};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    automation::register_audio_panel(registry);
    automation::register_document_check(registry);
    concurrency::register_audio_panel(registry);
    concurrency::register_document_check(registry);
    modulators::register_audio_panel(registry);
    modulators::register_document_check(registry);
    parameters::register_audio_panel(registry);
}

/// Change the event and save it as one undo step, returning whether it saved.
fn write_event(
    document: &mut DocumentSession,
    label: &str,
    change: impl FnOnce(&mut AudioEvent) -> Result<(), String>,
) -> Result<bool, PanelError> {
    let mut event: AudioEvent = document.read()?;
    change(&mut event).map_err(PanelError::InvalidInput)?;
    Ok(document.write(label, event)?)
}

#[cfg(test)]
#[path = "../tests/sync/catalog.rs"]
mod catalog_tests;
#[cfg(test)]
#[path = "../tests/sync/concurrency.rs"]
mod concurrency_tests;
#[cfg(test)]
#[path = "../tests/sync/modulator.rs"]
mod modulator_tests;
#[cfg(test)]
#[path = "../tests/sync/names.rs"]
mod names_tests;
#[cfg(test)]
#[path = "../tests/sync.rs"]
mod tests;
