//! The text of the instrument fields: how a row reads, and how it is shown.
//! Tables are rows of text, one element per line, so an edit stays one field.

use acacia_audio::engine::RawId as _;
use acacia_audio::{
    AudioBusId, AudioEffectParameterValue, AudioEffectPreset, AudioEventDefinition, AudioFade, AudioSendTap,
    CurveShape, EventLayer, VoiceSend,
};

use acacia_audio_session_editor::document::{Diagnostic, PanelError, PanelHost};

pub(crate) fn error(field: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(Some(field), message)
}

/// The non-empty lines of a table field, trimmed.
pub(crate) fn rows(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|row| !row.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A finite number. The runtime refuses the others, and TOML would keep them.
pub(crate) fn number(field: &str, text: &str) -> Result<f32, Diagnostic> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| error(field, format!("'{}' is not a number.", text.trim())))
}

pub(super) fn whole(field: &str, text: &str) -> Result<u32, Diagnostic> {
    text.trim()
        .parse::<u32>()
        .map_err(|_| error(field, format!("'{}' is not a whole number.", text.trim())))
}

/// `<seconds> [shape]`. An empty field is no fade.
pub(crate) fn parse_fade(field: &str, text: &str) -> Result<AudioFade, Diagnostic> {
    let mut words = text.split_whitespace();
    let Some(seconds) = words.next() else {
        return Ok(AudioFade::IMMEDIATE);
    };
    let seconds = number(field, seconds)?;
    if seconds < 0.0 {
        return Err(error(field, "A fade cannot take negative time."));
    }
    let shape = match words.next() {
        None | Some("linear") => CurveShape::Linear,
        Some("ease_in") => CurveShape::EaseIn,
        Some("ease_out") => CurveShape::EaseOut,
        Some("s_curve") => CurveShape::SCurve,
        Some("log") => CurveShape::Log,
        Some("exponential") => CurveShape::Exponential,
        Some("constant") => CurveShape::Constant,
        Some(other) => {
            return Err(error(
                field,
                format!("'{other}' is not linear, ease_in, ease_out, s_curve, log, exponential or constant."),
            ));
        }
    };
    if words.next().is_some() {
        return Err(error(field, "A fade is its seconds, then its shape."));
    }
    Ok(AudioFade { seconds, shape })
}

pub(crate) fn fade_text(fade: AudioFade) -> String {
    let shape = match fade.shape {
        CurveShape::Linear => "linear",
        CurveShape::EaseIn => "ease_in",
        CurveShape::EaseOut => "ease_out",
        CurveShape::SCurve => "s_curve",
        CurveShape::Log => "log",
        CurveShape::Exponential => "exponential",
        CurveShape::Constant => "constant",
    };
    format!("{} {shape}", fade.seconds)
}

/// `<reference>[, volume=v][, rate=r]`, or `event <reference>` for a layer an
/// event supplies.
pub(super) fn parse_layer(field: &str, row: &str) -> Result<EventLayer, Diagnostic> {
    let mut parts = row.split(',').map(str::trim);
    let source = parts.next().unwrap_or_default();
    let mut layer = EventLayer::default();
    match source.strip_prefix("event ") {
        Some(event) => layer.event = Some(event.trim().to_owned()),
        None => layer.clip = source.to_owned(),
    }
    for part in parts {
        match part.split_once('=').map(|(key, value)| (key.trim(), value)) {
            Some(("volume", value)) => layer.volume = number(field, value)?,
            Some(("rate", value)) => layer.playback_rate = number(field, value)?,
            _ => {
                return Err(error(
                    field,
                    format!("'{part}' is not volume=<number> or rate=<number>."),
                ));
            }
        }
    }
    Ok(layer)
}

pub(super) fn layer_row(layer: &EventLayer) -> String {
    let mut row = match &layer.event {
        Some(event) => format!("event {event}"),
        None => layer.clip.clone(),
    };
    if layer.volume != 1.0 {
        row.push_str(&format!(", volume={}", layer.volume));
    }
    if layer.playback_rate != 1.0 {
        row.push_str(&format!(", rate={}", layer.playback_rate));
    }
    row
}

/// `<bus id>=<level>[, pre]`, with the bus's id as the runtime holds it.
pub(super) fn parse_send(field: &str, row: &str) -> Result<VoiceSend, Diagnostic> {
    let (target, tap) = match row.split_once(',') {
        Some((target, tap)) => (target, tap.trim()),
        None => (row, ""),
    };
    let tap = match tap {
        "" | "post" => AudioSendTap::PostFader,
        "pre" => AudioSendTap::PreFader,
        other => return Err(error(field, format!("'{other}' is not pre or post."))),
    };
    let (bus, level) = target
        .split_once('=')
        .ok_or_else(|| error(field, format!("'{row}' is not <bus id>=<level>.")))?;
    Ok(VoiceSend {
        bus: AudioBusId::from_raw(whole(field, bus)?),
        level: number(field, level)?,
        tap,
    })
}

pub(super) fn send_row(send: &VoiceSend) -> String {
    let tap = match send.tap {
        AudioSendTap::PreFader => ", pre",
        AudioSendTap::PostFader => "",
    };
    format!("{}={}{tap}", send.bus.raw(), send.level)
}

fn effect_kind(preset: &AudioEffectPreset) -> String {
    format!("{:?}", preset.effect.kind())
}

/// `<kind>[, bypass][, <parameter index>=<value>]`. Values the row cannot show,
/// which are not numbers, stay as they are in the document.
pub(super) fn effect_row(preset: &AudioEffectPreset) -> String {
    let mut row = effect_kind(preset);
    if preset.bypass {
        row.push_str(", bypass");
    }
    for (index, value) in &preset.parameters {
        if let AudioEffectParameterValue::Float(value) = value {
            row.push_str(&format!(", {index}={value}"));
        }
    }
    row
}

/// Apply the rows to the presets the document already has. They edit in place:
/// a row cannot add, remove, reorder or replace an effect.
pub(super) fn apply_effect_rows(field: &str, effects: &mut [AudioEffectPreset], text: &str) -> Result<(), Diagnostic> {
    let rows = rows(text);
    if rows.len() != effects.len() {
        return Err(error(
            field,
            format!(
                "This event has {} voice effects, one row each; add or remove them in the Source panel.",
                effects.len()
            ),
        ));
    }
    for (preset, row) in effects.iter_mut().zip(&rows) {
        let mut parts = row.split(',').map(str::trim);
        let kind = parts.next().unwrap_or_default();
        if kind != effect_kind(preset) {
            return Err(error(
                field,
                format!(
                    "'{kind}' replaces a {}; change an effect's kind in the Source panel.",
                    effect_kind(preset)
                ),
            ));
        }
        let mut bypass = false;
        let mut values = Vec::new();
        for part in parts {
            if part == "bypass" {
                bypass = true;
                continue;
            }
            let (index, value) = part
                .split_once('=')
                .ok_or_else(|| error(field, format!("'{part}' is not bypass or <index>=<value>.")))?;
            values.push((whole(field, index)? as usize, number(field, value)?));
        }
        preset.bypass = bypass;
        preset.parameters.retain_mut(|(index, value)| {
            if !matches!(value, AudioEffectParameterValue::Float(_)) {
                return true;
            }
            let row_value = values.iter().position(|(row_index, _)| row_index == index);
            match row_value {
                Some(position) => {
                    *value = AudioEffectParameterValue::Float(values.remove(position).1);
                    true
                }
                None => false,
            }
        });
        preset.parameters.extend(
            values
                .into_iter()
                .map(|(index, value)| (index, AudioEffectParameterValue::Float(value))),
        );
    }
    Ok(())
}

/// Stage `edit` on the event, or report why it was refused and leave the event
/// as it was. The event comes back only when it changed hands.
pub(crate) fn edit_event(
    host: &mut PanelHost<'_>,
    edit: impl FnOnce(&mut AudioEventDefinition) -> Result<(), Diagnostic>,
) -> Result<Option<AudioEventDefinition>, PanelError> {
    let mut draft: AudioEventDefinition = host.document.read()?;
    if let Err(diagnostic) = edit(&mut draft) {
        host.document.clear_diagnostics();
        host.document.report(diagnostic);
        return Ok(None);
    }
    let stored = draft.clone();
    host.document
        .stage(|event: &mut AudioEventDefinition| *event = stored)?;
    Ok(Some(draft))
}

/// Show or hide a part of the panel's document.
pub(crate) fn show_part(host: &PanelHost<'_>, id: &str, visible: bool) -> Result<(), PanelError> {
    let element = host
        .presentation
        .get_element_by_id(id)?
        .ok_or_else(|| PanelError::MissingElement { id: id.into() })?;
    element.set_hidden(!visible)?;
    Ok(())
}
