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
mod project;

use acacia_audio::AudioEventDefinition;

use crate::document::DocumentSession;

/// Change the event and save it as one undo step, returning whether it saved. A
/// change the document's checks refuse leaves the text as it was, with the
/// reasons in its diagnostics.
fn write_event(
    document: &mut DocumentSession,
    label: &str,
    change: impl FnOnce(&mut AudioEventDefinition) -> Result<(), String>,
) -> Result<bool, String> {
    let mut event: AudioEventDefinition = document.read()?;
    change(&mut event)?;
    let before = document.text().to_string();
    document.stage(|stored: &mut AudioEventDefinition| *stored = event)?;
    if document.save(label)? {
        return Ok(true);
    }
    let reasons = document.diagnostics().to_vec();
    document.set_text(before);
    for reason in reasons {
        document.report(reason);
    }
    Ok(false)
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
