//! The event's named jumps: where each goes, when it may fire and which boundary
//! it waits for. The DSP and beat clocks place them; the rows only say what the
//! runtime reads.

use acacia_audio::AudioEventDefinition;
use acacia_ui_api::UIEvent;

use crate::event::instrument_kind;
use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelError, PanelHost, action_text};

use super::fields::{edit_event, error, plays_own_clips, refusal, show_part};
use super::transition_rows::{parse_transitions, transitions_text};

const ROWS: &str = "transition-rows";
const NOTE: &str = "transition-note";
const FIELDS: &str = "transition-part-fields";

acacia_editor_rs::package_asset!("music/transitions.html");

audio_panel! {
    id: "acacia-audio.music.transitions",
    title: "Transitions",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/music/transitions.html",
    landmark: ROWS,
    order: 70,
    actions: &[ROWS],
    make: || Box::new(TransitionPanel),
}

/// A transition jumps along the event's own clip timeline, so the others cannot
/// hold one.
fn may_edit(event: &AudioEventDefinition) -> Result<(), Diagnostic> {
    if plays_own_clips(&event.instrument) {
        return Ok(());
    }
    Err(error(
        "timeline.transitions",
        format!(
            "A {} instrument plays no clip timeline of its own to transition within.",
            instrument_kind(&event.instrument)
        ),
    ))
}

/// The text of the rows.
pub(super) fn apply_rows(event: &mut AudioEventDefinition, text: &str) -> Result<(), Diagnostic> {
    may_edit(event)?;
    event.timeline.transitions = parse_transitions(text, &event.timeline.transitions)?;
    Ok(())
}

fn show_note(host: &PanelHost<'_>, event: &AudioEventDefinition) -> Result<(), PanelError> {
    let note = match may_edit(event) {
        Ok(()) => refusal(event),
        Err(refused) => refused.message,
    };
    host.set_text(NOTE, &note)
}

struct TransitionPanel;

impl AudioPanel for TransitionPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let event: AudioEventDefinition = host.document.read()?;
        show_part(host, FIELDS, may_edit(&event).is_ok())?;
        let text = transitions_text(&event.timeline.transitions).map_err(PanelError::InvalidInput)?;
        host.set_text(ROWS, &text)?;
        show_note(host, &event)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: &UIEvent) -> Result<(), PanelError> {
        let Some(text) = action_text(action)? else {
            return Ok(());
        };
        match edit_event(host, |event| apply_rows(event, &text))? {
            // The field keeps what is being typed into it.
            Some(event) => show_note(host, &event),
            None => Ok(()),
        }
    }
}
