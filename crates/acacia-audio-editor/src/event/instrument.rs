//! The event's instrument panel: what it plays, and how it reaches the mix.

use acacia_audio::{AudioEventDefinition, Instrument, SelectionMode};
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use crate::document::{
    AudioPanel, PanelHost, action_text, asset_reference_diagnostics, audio_panel,
};

use super::EVENT_DATA_TYPE;
use super::fields::{effect_row, fade_text, layer_row, send_row, show_part};
use super::instrument_edit::*;

const KIND: &str = "instrument-kind";
const NOTE: &str = "instrument-note";
const DEPENDENCIES: &str = "instrument-dependencies";
const SELECTION: &str = "instrument-selection";
const CLIPS_PART: &str = "instrument-part-clips";
const SELECTION_PART: &str = "instrument-part-selection";
const SCATTER_PART: &str = "instrument-part-scatter";
const LAYERS_PART: &str = "instrument-part-layers";
const VOICE_PART: &str = "instrument-part-voice";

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
        SELECT_RANDOM, SELECT_SEQUENTIAL, SELECT_SHUFFLE, SELECT_NO_REPEAT,
        CLIPS, SCATTER_MIN, SCATTER_MAX, SCATTER_SPREAD, SCATTER_COUNT, LAYERS,
        FADE_IN, FADE_OUT, BUS, SENDS, EFFECTS,
    ],
    make: || Box::new(InstrumentPanel),
}

struct InstrumentPanel;

impl AudioPanel for InstrumentPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        show(host, &event)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        let text = action_text(&action)?;
        let clicked = action.event.what() == (UiEventId::Click, UiEventPhase::End);
        if text.is_none() && !clicked {
            return Ok(());
        }
        let mut draft: AudioEventDefinition = host.document.read()?;
        let edit = match &text {
            Some(text) => apply_text(&mut draft, id, text),
            None => apply_click(&mut draft, id),
        };
        if let Err(diagnostic) = edit {
            host.document.clear_diagnostics();
            host.document.report(diagnostic);
            return Ok(());
        }
        let stored = draft.clone();
        host.document
            .stage(|event: &mut AudioEventDefinition| *event = stored)?;
        // A field keeps what is being typed into it; a button changes the rest.
        if clicked {
            show(host, &draft)
        } else {
            show_dependencies(host, &draft)
        }
    }
}

fn show_dependencies(host: &PanelHost<'_>, event: &AudioEventDefinition) -> Result<(), String> {
    let rows = dependency_rows(event, |reference| {
        asset_reference_diagnostics([reference]).is_empty()
    });
    host.set_text(DEPENDENCIES, &rows)
}

fn show(host: &PanelHost<'_>, event: &AudioEventDefinition) -> Result<(), String> {
    let instrument = &event.instrument;
    host.set_text(KIND, instrument_kind(instrument))?;
    host.set_text(NOTE, &read_only_note(instrument).unwrap_or_default())?;
    show_instrument(host, instrument)?;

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

fn show_instrument(host: &PanelHost<'_>, instrument: &Instrument) -> Result<(), String> {
    let clips = match instrument {
        Instrument::Single { clip } => Some(clip.clone()),
        Instrument::Multi { clips, .. } | Instrument::Scatterer { clips, .. } => {
            Some(clips.join("\n"))
        }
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
