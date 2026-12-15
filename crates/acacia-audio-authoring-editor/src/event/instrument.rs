//! The event's instrument panel: what it plays, and how it reaches the mix.

use acacia_audio::{AudioEvent, Instrument, SelectionMode};
use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{
    AudioPanel, PanelError, PanelHost, action_text, asset_reference_diagnostics,
};

use super::fields::{edit_event, effect_row, fade_text, layer_row, send_row, show_part};
use super::instrument_edit::*;
use super::programmer::ProgrammerPreview;
use super::variants::*;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;

const KIND: &str = "instrument-kind";
const NOTE: &str = "instrument-note";
const RESTRICTION: &str = "instrument-restriction";
const DEPENDENCIES: &str = "instrument-dependencies";
const SELECTION: &str = "instrument-selection";
const CLIPS_PART: &str = "instrument-part-clips";
const SELECTION_PART: &str = "instrument-part-selection";
const SCATTER_PART: &str = "instrument-part-scatter";
const LAYERS_PART: &str = "instrument-part-layers";
const VOICE_PART: &str = "instrument-part-voice";
const PREVIEW_CLIP: &str = "programmer-preview-clip";
const PREVIEW: &str = "programmer-preview";
const PREVIEW_STOP: &str = "programmer-stop";
const PREVIEW_STATUS: &str = "programmer-status";

acacia_editor_rs::package_asset!("event/instrument.html");

audio_panel! {
    id: "acacia-audio.event.instrument",
    title: "Instrument",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/event/instrument.html",
    landmark: KIND,
    order: 10,
    actions: &[
        KIND_SINGLE, KIND_MULTI, KIND_SCATTERER, KIND_LAYERED,
        KIND_NESTED, KIND_COMMAND, KIND_SNAPSHOT, KIND_PROGRAMMER, KIND_SWITCH,
        SELECT_RANDOM, SELECT_SEQUENTIAL, SELECT_SHUFFLE, SELECT_NO_REPEAT,
        CLIPS, SCATTER_MIN, SCATTER_MAX, SCATTER_SPREAD, SCATTER_COUNT, LAYERS,
        FADE_IN, FADE_OUT, BUS, SENDS, EFFECTS,
        NESTED_EVENT, NESTED_PARAMETERS, NESTED_INHERIT_PARAMETERS, NESTED_INHERIT_BUS,
        COMMAND_START, COMMAND_STOP, COMMAND_SET, COMMAND_SET_GLOBAL,
        COMMAND_EVENT, COMMAND_PARAMETER, COMMAND_VALUE, COMMAND_FADE, COMMAND_PARAMETERS,
        SNAPSHOT_REFERENCE, SNAPSHOT_DURATION, PROGRAMMER_NAME,
        PREVIEW_CLIP, PREVIEW, PREVIEW_STOP,
    ],
    make: || Box::new(InstrumentPanel::default()),
}

#[derive(Default)]
struct InstrumentPanel {
    /// The clip an audition answers its request with. It belongs to the
    /// audition, not the document: the game answers the event it plays.
    binding: String,
    /// Dropped with the panel, which ends the audition.
    preview: Option<ProgrammerPreview>,
}

impl InstrumentPanel {
    fn audition(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        self.preview = None;
        let draft: AudioEvent = host.document.read()?;
        match ProgrammerPreview::start(draft, &self.binding) {
            Ok(preview) => self.preview = Some(preview),
            Err(reason) => host.set_text(PREVIEW_STATUS, &reason)?,
        }
        Ok(())
    }
}

impl AudioPanel for InstrumentPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let event: AudioEvent = host.document.read()?;
        show(host, &event)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        let id = action
            .authored_id()
            .map_err(|error| PanelError::Ui(error.to_string()))?;
        let text = action_text(&action)?;
        let clicked = action.event.what() == (UiEventId::Click, UiEventPhase::End);
        if text.is_none() && !clicked {
            return Ok(());
        }
        match id {
            PREVIEW_CLIP => {
                self.binding = text.unwrap_or_default();
                return Ok(());
            }
            PREVIEW => return self.audition(host),
            PREVIEW_STOP => {
                self.preview = None;
                return host.set_text(PREVIEW_STATUS, "Stopped.");
            }
            _ => {}
        }
        let edited = edit_event(host, |draft| match &text {
            Some(text) => apply_text(draft, id, text),
            None => apply_click(draft, id),
        })?;
        let Some(draft) = edited else {
            return Ok(());
        };
        // A field keeps what is being typed into it; a button changes the rest.
        if clicked {
            show(host, &draft)
        } else {
            show_dependencies(host, &draft)
        }
    }

    fn poll(&mut self) -> Option<(&'static str, String)> {
        let state = self.preview.as_ref()?.report()?;
        if state.is_over() {
            self.preview = None;
        }
        Some((PREVIEW_STATUS, state.text()))
    }
}

fn show_dependencies(host: &PanelHost<'_>, event: &AudioEvent) -> Result<(), PanelError> {
    let rows = dependency_rows(event, |reference| asset_reference_diagnostics([reference]).is_empty());
    host.set_text(DEPENDENCIES, &rows)
}

fn show(host: &PanelHost<'_>, event: &AudioEvent) -> Result<(), PanelError> {
    let instrument = &event.instrument;
    host.set_text(KIND, instrument_kind(instrument))?;
    host.set_text(NOTE, &read_only_note(instrument).unwrap_or_default())?;
    host.set_text(RESTRICTION, restriction(instrument))?;
    show_instrument(host, instrument)?;
    show_variant(host, instrument)?;

    host.set_text(FADE_IN, &fade_text(event.fade_in))?;
    host.set_text(FADE_OUT, &fade_text(event.fade_out))?;
    host.set_text(BUS, &event.bus)?;
    show_part(host, VOICE_PART, holds_voices(instrument))?;
    let sends: Vec<String> = event.sends.iter().map(send_row).collect();
    host.set_text(SENDS, &sends.join("\n"))?;
    let effects: Vec<String> = event.effects.iter().map(effect_row).collect();
    host.set_text(EFFECTS, &effects.join("\n"))?;
    show_dependencies(host, event)
}

fn show_instrument(host: &PanelHost<'_>, instrument: &Instrument) -> Result<(), PanelError> {
    let clips = match instrument {
        Instrument::Single { clip } => Some(clip.clone()),
        Instrument::Multi { clips, .. } | Instrument::Scatterer { clips, .. } => Some(clips.join("\n")),
        _ => None,
    };
    show_part(host, CLIPS_PART, clips.is_some())?;
    host.set_text(CLIPS, clips.as_deref().unwrap_or_default())?;

    let selection = match instrument {
        Instrument::Multi { selection, .. } => Some(selection_name(*selection)),
        _ => None,
    };
    show_part(host, SELECTION_PART, selection.is_some())?;
    host.set_text(SELECTION, selection.unwrap_or_default())?;

    match instrument {
        Instrument::Scatterer {
            interval_seconds: (min, max),
            spread,
            count,
            ..
        } => {
            show_part(host, SCATTER_PART, true)?;
            host.set_text(SCATTER_MIN, &min.to_string())?;
            host.set_text(SCATTER_MAX, &max.to_string())?;
            host.set_text(SCATTER_SPREAD, &spread.to_string())?;
            host.set_text(SCATTER_COUNT, &count.to_string())?;
        }
        _ => show_part(host, SCATTER_PART, false)?,
    }

    match instrument {
        Instrument::Layered { layers } => {
            show_part(host, LAYERS_PART, true)?;
            let rows: Vec<String> = layers.iter().map(layer_row).collect();
            host.set_text(LAYERS, &rows.join("\n"))
        }
        _ => show_part(host, LAYERS_PART, false),
    }
}

fn selection_name(mode: SelectionMode) -> &'static str {
    match mode {
        SelectionMode::Random => "random",
        SelectionMode::Sequential => "sequential",
        SelectionMode::Shuffle => "shuffle",
        SelectionMode::RandomNoRepeat => "random, no repeat",
    }
}
