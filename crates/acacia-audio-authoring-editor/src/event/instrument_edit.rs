//! Edits of an event's instrument, as plain functions over its definition, so
//! each holds without a window. A panel reads the document, applies one of
//! these, and stages the result; an edit that fails leaves the event as it was.

use std::collections::HashSet;

use acacia_audio::{AudioEventDefinition, EventLayer, Instrument, SelectionMode, Timeline};

use acacia_audio_session_editor::document::Diagnostic;

use super::fields::{
    apply_effect_rows, error, number, parse_fade, parse_layer, parse_send, rows, whole,
};
use super::switch::new_switch;
use super::variants::{
    COMMAND_SET, COMMAND_SET_GLOBAL, COMMAND_START, COMMAND_STOP, NESTED_INHERIT_BUS,
    NESTED_INHERIT_PARAMETERS, apply_variant_click, apply_variant_text, new_variant,
};

pub(super) const KIND_SINGLE: &str = "instrument-kind-single";
pub(super) const KIND_MULTI: &str = "instrument-kind-multi";
pub(super) const KIND_SCATTERER: &str = "instrument-kind-scatterer";
pub(super) const KIND_LAYERED: &str = "instrument-kind-layered";
pub(super) const KIND_NESTED: &str = "instrument-kind-nested";
pub(super) const KIND_COMMAND: &str = "instrument-kind-command";
pub(super) const KIND_SNAPSHOT: &str = "instrument-kind-snapshot";
pub(super) const KIND_PROGRAMMER: &str = "instrument-kind-programmer";
pub(super) const KIND_SWITCH: &str = "instrument-kind-switch";
pub(super) const SELECT_RANDOM: &str = "instrument-selection-random";
pub(super) const SELECT_SEQUENTIAL: &str = "instrument-selection-sequential";
pub(super) const SELECT_SHUFFLE: &str = "instrument-selection-shuffle";
pub(super) const SELECT_NO_REPEAT: &str = "instrument-selection-no-repeat";
pub(super) const CLIPS: &str = "instrument-clips";
pub(super) const SCATTER_MIN: &str = "scatter-min";
pub(super) const SCATTER_MAX: &str = "scatter-max";
pub(super) const SCATTER_SPREAD: &str = "scatter-spread";
pub(super) const SCATTER_COUNT: &str = "scatter-count";
pub(super) const LAYERS: &str = "instrument-layers";
pub(super) const FADE_IN: &str = "instrument-fade-in";
pub(super) const FADE_OUT: &str = "instrument-fade-out";
pub(super) const BUS: &str = "instrument-bus";
pub(super) const SENDS: &str = "instrument-sends";
pub(super) const EFFECTS: &str = "instrument-effects";

/// The instrument's name as its document spells it.
pub fn instrument_kind(instrument: &Instrument) -> &'static str {
    match instrument {
        Instrument::Command { .. } => "command",
        Instrument::Snapshot { .. } => "snapshot",
        Instrument::Nested { .. } => "nested",
        Instrument::Layered { .. } => "layered",
        Instrument::Single { .. } => "single",
        Instrument::Multi { .. } => "multi",
        Instrument::Scatterer { .. } => "scatterer",
        Instrument::Programmer { .. } => "programmer",
        Instrument::Switch(_) => "switch",
        Instrument::Playlist(_) => "playlist",
        Instrument::MusicSwitch(_) => "music_switch",
        Instrument::Dialogue(_) => "dialogue",
    }
}

/// Whether events of this instrument start voices of their own, which carry
/// sends, effects and a timeline. The runtime refuses those on the others.
pub(crate) fn holds_voices(instrument: &Instrument) -> bool {
    matches!(
        instrument,
        Instrument::Single { .. }
            | Instrument::Multi { .. }
            | Instrument::Scatterer { .. }
            | Instrument::Layered { .. }
            | Instrument::Programmer { .. }
    )
}

/// The panel that edits an instrument the instrument panel only shows, by its
/// title, or nothing for an instrument the instrument panel may turn into
/// another. What it cannot show, it never rewrites.
fn editing_panel(instrument: &Instrument) -> Option<&'static str> {
    match instrument {
        Instrument::Command { .. }
        | Instrument::Snapshot { .. }
        | Instrument::Nested { .. }
        | Instrument::Layered { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Programmer { .. }
        | Instrument::Switch(_) => None,
        Instrument::Playlist(_) => Some("Playlist"),
        Instrument::MusicSwitch(_) => Some("Transition Matrix"),
        Instrument::Dialogue(_) => Some("Dialogue"),
    }
}

/// What the panel says about an instrument it only shows.
pub(super) fn read_only_note(instrument: &Instrument) -> Option<String> {
    editing_panel(instrument).map(|panel| {
        format!(
            "A {} instrument is read-only here; the {panel} panel edits it.",
            instrument_kind(instrument)
        )
    })
}

/// The clips an instrument plays, carried across a change of kind.
fn clips_of(instrument: &Instrument) -> Vec<String> {
    match instrument {
        Instrument::Single { clip } if !clip.is_empty() => vec![clip.clone()],
        Instrument::Multi { clips, .. } | Instrument::Scatterer { clips, .. } => clips.clone(),
        Instrument::Layered { layers } => layers
            .iter()
            .filter(|layer| !layer.clip.is_empty())
            .map(|layer| layer.clip.clone())
            .collect(),
        _ => Vec::new(),
    }
}

/// Refuse an instrument without voices for an event that holds what only voices
/// carry, as the runtime would when it loads the event.
fn refuse_voiceless(event: &AudioEventDefinition, kind: &str) -> Result<(), Diagnostic> {
    let carries = !event.effects.is_empty()
        || !event.sends.is_empty()
        || !event.modulators.is_empty()
        || event.timeline != Timeline::default();
    if carries {
        return Err(error(
            "instrument",
            format!(
                "A {kind} instrument holds no voices; clear this event's sends, effects, modulators and timeline first."
            ),
        ));
    }
    Ok(())
}

/// The instrument of a kind without clips that `target` chooses, when it does.
fn variant_target(target: &str) -> Option<&'static str> {
    match target {
        KIND_NESTED => Some("nested"),
        KIND_COMMAND => Some("command"),
        KIND_SNAPSHOT => Some("snapshot"),
        KIND_PROGRAMMER => Some("programmer"),
        _ => None,
    }
}

fn convert(event: &mut AudioEventDefinition, target: &str) -> Result<(), Diagnostic> {
    if let Some(note) = read_only_note(&event.instrument) {
        return Err(error("instrument", note));
    }
    let same = instrument_kind(&event.instrument);
    if let Some(kind) = variant_target(target) {
        if kind != same {
            if kind != "programmer" {
                refuse_voiceless(event, kind)?;
            }
            if let Some(instrument) = new_variant(event, kind) {
                event.instrument = instrument;
            }
        }
        return Ok(());
    }
    if target == KIND_SWITCH {
        if same != "switch" {
            refuse_voiceless(event, "switch")?;
            event.instrument = new_switch(event);
        }
        return Ok(());
    }
    let clips = clips_of(&event.instrument);
    event.instrument = match target {
        KIND_SINGLE if same != "single" => Instrument::Single {
            clip: clips.into_iter().next().unwrap_or_default(),
        },
        KIND_MULTI if same != "multi" => Instrument::Multi {
            clips,
            selection: SelectionMode::Random,
            events: Vec::new(),
            sequence: None,
        },
        KIND_SCATTERER if same != "scatterer" => Instrument::Scatterer {
            clips,
            interval_seconds: (1.0, 2.0),
            spread: 0.0,
            count: 1,
        },
        KIND_LAYERED if same != "layered" => Instrument::Layered {
            layers: clips
                .into_iter()
                .map(|clip| EventLayer {
                    clip,
                    ..EventLayer::default()
                })
                .collect(),
        },
        _ => return Ok(()),
    };
    Ok(())
}

fn set_selection(event: &mut AudioEventDefinition, mode: SelectionMode) -> Result<(), Diagnostic> {
    let Instrument::Multi {
        selection,
        sequence,
        ..
    } = &mut event.instrument
    else {
        return Err(error("selection", "Only a multi instrument selects."));
    };
    *selection = mode;
    if mode != SelectionMode::Sequential {
        *sequence = None;
    }
    Ok(())
}

/// The press of a button.
pub(super) fn apply_click(event: &mut AudioEventDefinition, id: &str) -> Result<(), Diagnostic> {
    match id {
        KIND_SINGLE | KIND_MULTI | KIND_SCATTERER | KIND_LAYERED | KIND_NESTED | KIND_COMMAND
        | KIND_SNAPSHOT | KIND_PROGRAMMER | KIND_SWITCH => convert(event, id),
        SELECT_RANDOM => set_selection(event, SelectionMode::Random),
        SELECT_SEQUENTIAL => set_selection(event, SelectionMode::Sequential),
        SELECT_SHUFFLE => set_selection(event, SelectionMode::Shuffle),
        SELECT_NO_REPEAT => set_selection(event, SelectionMode::RandomNoRepeat),
        NESTED_INHERIT_PARAMETERS
        | NESTED_INHERIT_BUS
        | COMMAND_START
        | COMMAND_STOP
        | COMMAND_SET
        | COMMAND_SET_GLOBAL => apply_variant_click(event, id),
        _ => Ok(()),
    }
}

fn set_clips(instrument: &mut Instrument, text: &str) -> Result<(), Diagnostic> {
    let mut rows = rows(text);
    match instrument {
        Instrument::Single { clip } => {
            if rows.len() > 1 {
                return Err(error("clips", "A single instrument plays one clip."));
            }
            *clip = rows.pop().unwrap_or_default();
        }
        Instrument::Multi { clips, .. } | Instrument::Scatterer { clips, .. } => *clips = rows,
        _ => return Err(error("clips", "This instrument has no list of clips.")),
    }
    Ok(())
}

fn same_source(left: &EventLayer, right: &EventLayer) -> bool {
    left.clip == right.clip && left.event == right.event
}

/// Replace the layers with `text`, and let each keep its crossfade, which these
/// rows do not show: a row keeps the crossfade of the layer with its source,
/// and a row that changed its source keeps the one at its place.
fn set_layers(layers: &mut Vec<EventLayer>, text: &str) -> Result<(), Diagnostic> {
    let mut next = rows(text)
        .iter()
        .map(|row| parse_layer("layers", row))
        .collect::<Result<Vec<_>, _>>()?;
    let mut taken = HashSet::new();
    let mut settled = HashSet::new();
    for (row, layer) in next.iter_mut().enumerate() {
        let same = (0..layers.len())
            .find(|index| !taken.contains(index) && same_source(&layers[*index], layer));
        if let Some(index) = same {
            layer.crossfade.clone_from(&layers[index].crossfade);
            taken.insert(index);
            settled.insert(row);
        }
    }
    for (row, layer) in next.iter_mut().enumerate() {
        if !settled.contains(&row) && row < layers.len() && taken.insert(row) {
            layer.crossfade.clone_from(&layers[row].crossfade);
        }
    }
    *layers = next;
    Ok(())
}

fn scatterer_field(
    instrument: &mut Instrument,
    edit: impl FnOnce(&mut (f32, f32), &mut f32, &mut u32) -> Result<(), Diagnostic>,
) -> Result<(), Diagnostic> {
    let Instrument::Scatterer {
        interval_seconds,
        spread,
        count,
        ..
    } = instrument
    else {
        return Err(error("scatterer", "Only a scatterer has this field."));
    };
    edit(interval_seconds, spread, count)
}

/// The text of a field.
pub(super) fn apply_text(
    event: &mut AudioEventDefinition,
    id: &str,
    text: &str,
) -> Result<(), Diagnostic> {
    match id {
        CLIPS => set_clips(&mut event.instrument, text),
        SCATTER_MIN => scatterer_field(&mut event.instrument, |interval, _, _| {
            interval.0 = number("interval_seconds", text)?;
            Ok(())
        }),
        SCATTER_MAX => scatterer_field(&mut event.instrument, |interval, _, _| {
            interval.1 = number("interval_seconds", text)?;
            Ok(())
        }),
        SCATTER_SPREAD => scatterer_field(&mut event.instrument, |_, spread, _| {
            *spread = number("spread", text)?;
            Ok(())
        }),
        SCATTER_COUNT => scatterer_field(&mut event.instrument, |_, _, count| {
            *count = whole("count", text)?;
            Ok(())
        }),
        LAYERS => match &mut event.instrument {
            Instrument::Layered { layers } => set_layers(layers, text),
            _ => Err(error("layers", "Only a layered instrument has layers.")),
        },
        FADE_IN => {
            event.fade_in = parse_fade("fade_in", text)?;
            Ok(())
        }
        FADE_OUT => {
            event.fade_out = parse_fade("fade_out", text)?;
            Ok(())
        }
        BUS => {
            text.trim().clone_into(&mut event.bus);
            Ok(())
        }
        SENDS => {
            event.sends = rows(text)
                .iter()
                .map(|row| parse_send("sends", row))
                .collect::<Result<_, _>>()?;
            Ok(())
        }
        EFFECTS => apply_effect_rows("effects", &mut event.effects, text),
        _ => apply_variant_text(&mut event.instrument, id, text),
    }
}

/// What the event depends on, one reference per line, each marked when
/// `exists` cannot find it.
pub fn dependency_rows(event: &AudioEventDefinition, exists: impl Fn(&str) -> bool) -> String {
    let mut seen = HashSet::new();
    event
        .asset_references()
        .filter(|reference| seen.insert(*reference))
        .map(|reference| match exists(reference) {
            true => reference.to_owned(),
            false => format!("{reference} (missing)"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
#[path = "../tests/event/instrument_edit.rs"]
mod read_only_tests;
