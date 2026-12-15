//! What this event's voices do while they hold no physical slot, and how quiet
//! a voice may be before it gives one up.

use acacia_audio::AudioEvent;
use acacia_audio_mixer::event::virtual_behavior::VirtualBehavior;
use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelError, PanelHost, action_text};

use super::fields::{edit_event, error, number, show_part};
use super::instrument_edit::{holds_voices, instrument_kind};
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;

pub(super) const CONTINUE: &str = "virtual-continue";
pub(super) const KILL: &str = "virtual-kill";
pub(super) const FROM_BEGINNING: &str = "virtual-from-beginning";
pub(super) const FROM_ELAPSED: &str = "virtual-from-elapsed";
pub(super) const THRESHOLD: &str = "virtual-threshold";
const BEHAVIOR: &str = "virtual-behavior";
const NOTE: &str = "virtual-note";
const FIELDS: &str = "virtual-part-fields";

acacia_editor_rs::package_asset!("event/virtualization.html");

audio_panel! {
    id: "acacia-audio.event.virtualization",
    title: "Virtual Voices",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/event/virtualization.html",
    landmark: BEHAVIOR,
    order: 50,
    actions: &[CONTINUE, KILL, FROM_BEGINNING, FROM_ELAPSED, THRESHOLD],
    make: || Box::new(VirtualPanel),
}

fn behavior_of(id: &str) -> Option<VirtualBehavior> {
    match id {
        CONTINUE => Some(VirtualBehavior::Continue),
        KILL => Some(VirtualBehavior::Kill),
        FROM_BEGINNING => Some(VirtualBehavior::PlayFromBeginning),
        FROM_ELAPSED => Some(VirtualBehavior::PlayFromElapsed),
        _ => None,
    }
}

fn behavior_text(behavior: VirtualBehavior) -> &'static str {
    match behavior {
        VirtualBehavior::Continue => "keep the clip's place while silent",
        VirtualBehavior::Kill => "stop for good",
        VirtualBehavior::PlayFromBeginning => "resume from the clip's start",
        VirtualBehavior::PlayFromElapsed => "resume where the clip would be",
    }
}

/// An event without voices of its own cannot hold these: the runtime refuses
/// any timeline on one.
fn may_edit(event: &AudioEvent) -> Result<(), Diagnostic> {
    if holds_voices(&event.instrument) {
        return Ok(());
    }
    Err(error(
        "timeline.virtualization",
        format!(
            "A {} instrument holds no voices to make virtual.",
            instrument_kind(&event.instrument)
        ),
    ))
}

/// The press of a button.
pub(super) fn apply_click(event: &mut AudioEvent, id: &str) -> Result<(), Diagnostic> {
    may_edit(event)?;
    if let Some(behavior) = behavior_of(id) {
        event.timeline.virtualization.behavior = behavior;
    }
    Ok(())
}

/// The threshold's text, where none leaves a voice physical however quiet.
pub(super) fn apply_threshold(event: &mut AudioEvent, text: &str) -> Result<(), Diagnostic> {
    may_edit(event)?;
    event.timeline.virtualization.volume_threshold_db = match text.trim() {
        "" => None,
        decibels => Some(number("volume_threshold_db", decibels)?),
    };
    Ok(())
}

fn show(host: &PanelHost<'_>, event: &AudioEvent) -> Result<(), PanelError> {
    if let Err(refusal) = may_edit(event) {
        show_part(host, FIELDS, false)?;
        host.set_text(BEHAVIOR, "")?;
        return host.set_text(NOTE, &refusal.message);
    }
    show_part(host, FIELDS, true)?;
    host.set_text(NOTE, "")?;
    let settings = event.timeline.virtualization;
    host.set_text(BEHAVIOR, behavior_text(settings.behavior))?;
    host.set_text(
        THRESHOLD,
        &settings
            .volume_threshold_db
            .map_or_else(String::new, |decibels| decibels.to_string()),
    )
}

struct VirtualPanel;

impl AudioPanel for VirtualPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let event: AudioEvent = host.document.read()?;
        show(host, &event)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        let id = action
            .authored_id()
            .map_err(|error| PanelError::Ui(error.to_string()))?;
        if let Some(text) = action_text(&action)? {
            edit_event(host, |event| apply_threshold(event, &text))?;
        } else if action.event.what() == (UiEventId::Click, UiEventPhase::End)
            && let Some(event) = edit_event(host, |event| apply_click(event, id))?
        {
            show(host, &event)?;
        }
        Ok(())
    }
}
