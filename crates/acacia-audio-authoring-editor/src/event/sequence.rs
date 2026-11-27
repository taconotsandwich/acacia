//! The sequence panel: how a multi instrument walks its entries, and the events
//! it nests among them.

use acacia_audio::{AudioEventDefinition, Instrument, SelectionMode};
use acacia_audio_event_model::{sequence::SequenceMode, sequence::SequenceSettings};
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelHost, action_text};

use super::fields::{edit_event, error, fade_text, parse_fade, rows, show_part, whole};
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;

pub(super) const MODE_OFF: &str = "sequence-off";
pub(super) const MODE_STEP: &str = "sequence-step";
pub(super) const MODE_CONTINUOUS: &str = "sequence-continuous";
pub(super) const LOOP_COUNT: &str = "sequence-loop-count";
pub(super) const ITEM_CROSSFADE: &str = "sequence-crossfade";
pub(super) const CLIPS: &str = "sequence-clips";
pub(super) const EVENTS: &str = "sequence-events";
const MODE: &str = "sequence-mode";
const NOTE: &str = "sequence-note";
const FIELDS: &str = "sequence-part-fields";
const CONTINUOUS: &str = "sequence-part-continuous";

acacia_editor_rs::package_asset!("event/sequence.html");

audio_panel! {
    id: "acacia-audio.event.sequence",
    title: "Sequence",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/event/sequence.html",
    landmark: MODE,
    order: 30,
    actions: &[MODE_OFF, MODE_STEP, MODE_CONTINUOUS, LOOP_COUNT, ITEM_CROSSFADE, CLIPS, EVENTS],
    make: || Box::new(SequencePanel),
}

fn set_mode(
    event: &mut AudioEventDefinition,
    mode: Option<SequenceMode>,
) -> Result<(), Diagnostic> {
    let Instrument::Multi {
        selection,
        sequence,
        ..
    } = &mut event.instrument
    else {
        return Err(error(
            "sequence",
            "Only a multi instrument plays in sequence.",
        ));
    };
    match mode {
        None => *sequence = None,
        Some(mode) => {
            *selection = SelectionMode::Sequential;
            sequence.get_or_insert_with(SequenceSettings::default).mode = mode;
        }
    }
    Ok(())
}

/// The press of a button.
pub(super) fn apply_click(event: &mut AudioEventDefinition, id: &str) -> Result<(), Diagnostic> {
    match id {
        MODE_OFF => set_mode(event, None),
        MODE_STEP => set_mode(event, Some(SequenceMode::Step)),
        MODE_CONTINUOUS => set_mode(event, Some(SequenceMode::Continuous)),
        _ => Ok(()),
    }
}

fn settings(event: &mut AudioEventDefinition) -> Result<&mut SequenceSettings, Diagnostic> {
    match &mut event.instrument {
        Instrument::Multi {
            sequence: Some(settings),
            ..
        } => Ok(settings),
        _ => Err(error("sequence", "This event plays no sequence.")),
    }
}

/// The text of a field.
pub(super) fn apply_text(
    event: &mut AudioEventDefinition,
    id: &str,
    text: &str,
) -> Result<(), Diagnostic> {
    match id {
        LOOP_COUNT => settings(event)?.loop_count = whole("loop_count", text)?,
        ITEM_CROSSFADE => settings(event)?.item_crossfade = parse_fade("item_crossfade", text)?,
        CLIPS | EVENTS => {
            let Instrument::Multi { clips, events, .. } = &mut event.instrument else {
                return Err(error("clips", "Only a multi instrument has entries."));
            };
            *(if id == CLIPS { clips } else { events }) = rows(text);
        }
        _ => {}
    }
    Ok(())
}

struct SequencePanel;

impl AudioPanel for SequencePanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        show(host, &event)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        let text = action_text(&action)?;
        let clicked = matches!(id, MODE_OFF | MODE_STEP | MODE_CONTINUOUS)
            && action.event.what() == (UiEventId::Click, UiEventPhase::End);
        if text.is_none() && !clicked {
            return Ok(());
        }
        let edited = edit_event(host, |draft| match &text {
            Some(text) => apply_text(draft, id, text),
            None => apply_click(draft, id),
        })?;
        match edited {
            // A field keeps what is being typed into it.
            Some(draft) if clicked => show(host, &draft),
            Some(draft) => show_note(host, &draft),
            None => Ok(()),
        }
    }
}

fn mode_text(sequence: Option<&SequenceSettings>) -> &'static str {
    match sequence.map(|settings| settings.mode) {
        None => "off",
        Some(SequenceMode::Step) => "step: each start plays the next entry",
        Some(SequenceMode::Continuous) => "continuous: one start plays through the entries",
    }
}

/// What the panel says of the event as it stands. For a multi instrument that is
/// what the runtime would say to it, and what a save refuses for.
pub(super) fn note(event: &AudioEventDefinition) -> String {
    match &event.instrument {
        Instrument::Multi { .. } => event
            .validate()
            .err()
            .map_or_else(String::new, |reason| reason.to_string()),
        _ => "Only a multi instrument plays in sequence.".to_owned(),
    }
}

fn show_note(host: &PanelHost<'_>, event: &AudioEventDefinition) -> Result<(), String> {
    host.set_text(NOTE, &note(event))
}

fn show(host: &PanelHost<'_>, event: &AudioEventDefinition) -> Result<(), String> {
    show_note(host, event)?;
    let Instrument::Multi {
        clips,
        events,
        sequence,
        ..
    } = &event.instrument
    else {
        host.set_text(MODE, "")?;
        return show_part(host, FIELDS, false);
    };
    show_part(host, FIELDS, true)?;
    host.set_text(MODE, mode_text(sequence.as_ref()))?;
    host.set_text(CLIPS, &clips.join("\n"))?;
    host.set_text(EVENTS, &events.join("\n"))?;
    let continuous = sequence.filter(|settings| settings.mode == SequenceMode::Continuous);
    show_part(host, CONTINUOUS, continuous.is_some())?;
    let settings = continuous.unwrap_or_default();
    host.set_text(LOOP_COUNT, &settings.loop_count.to_string())?;
    host.set_text(ITEM_CROSSFADE, &fade_text(settings.item_crossfade))
}
