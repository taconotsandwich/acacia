//! What the music panels share: how a field's text reads and shows, and how an
//! edit reaches the document. Tables are rows of text, one element per line, so
//! an edit stays one field.

use acacia_audio::{AudioEventDefinition, Instrument, Quantization, SelectionMode};
use acacia_audio_event_model::{
    sequence::SequenceMode, sequence::SequenceSettings, stinger::MusicSync,
};

use crate::event::instrument_kind;
pub(super) use crate::event::{
    edit_event, error, fade_text, holds_voices, number, parse_fade, rows, show_part,
};
use acacia_audio_session_editor::document::Diagnostic;

/// A row's first word, and the rest of it.
pub(super) fn first_word(row: &str) -> (&str, &str) {
    let row = row.trim();
    row.split_once(char::is_whitespace)
        .map_or((row, ""), |(word, rest)| (word, rest.trim()))
}

/// A finite number, for what the runtime holds as a double: times and tempos.
pub(super) fn double(field: &str, text: &str) -> Result<f64, Diagnostic> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| error(field, format!("'{}' is not a number.", text.trim())))
}

/// `<low>..<high>`.
pub(super) fn span(field: &str, text: &str) -> Result<(f32, f32), Diagnostic> {
    let (low, high) = text
        .split_once("..")
        .ok_or_else(|| error(field, format!("'{}' is not <low>..<high>.", text.trim())))?;
    Ok((number(field, low)?, number(field, high)?))
}

/// A boundary as the runtime spells it, such as `next_beat`, with the multiple
/// after it for the two that take one: `next_beat_multiple 3`. The runtime's own
/// names decide what is known, so a boundary it adds reads here too.
pub(super) fn parse_quantization(field: &str, text: &str) -> Result<Quantization, Diagnostic> {
    let refused = || {
        error(
            field,
            format!(
                "'{}' is not a quantization, such as next_beat.",
                text.trim()
            ),
        )
    };
    let (name, multiple) = first_word(text);
    let mut table = toml::Table::new();
    table.insert("type".to_owned(), name.into());
    if !multiple.is_empty() {
        let multiple = multiple.parse::<u8>().map_err(|_| refused())?;
        table.insert("multiple".to_owned(), i64::from(multiple).into());
    }
    table.try_into().map_err(|_| refused())
}

pub(super) fn quantization_text(quantization: Quantization) -> Result<String, String> {
    let table = toml::Table::try_from(quantization).map_err(|error| error.to_string())?;
    let name = table
        .get("type")
        .and_then(toml::Value::as_str)
        .unwrap_or("");
    Ok(
        match table.get("multiple").and_then(toml::Value::as_integer) {
            Some(multiple) => format!("{name} {multiple}"),
            None => name.to_owned(),
        },
    )
}

/// `immediate`, `next_beat`, `next_bar`, `next_cue <name>` or `exit_cue`.
pub(super) fn parse_sync(field: &str, text: &str) -> Result<MusicSync, Diagnostic> {
    let (word, name) = first_word(text);
    match (word, name) {
        ("immediate", "") => Ok(MusicSync::Immediate),
        ("next_beat", "") => Ok(MusicSync::NextBeat),
        ("next_bar", "") => Ok(MusicSync::NextBar),
        ("exit_cue", "") => Ok(MusicSync::ExitCue),
        ("next_cue", name) if !name.is_empty() => Ok(MusicSync::NextCue {
            name: name.to_owned(),
        }),
        _ => Err(error(
            field,
            format!(
                "'{}' is not immediate, next_beat, next_bar, next_cue <name> or exit_cue.",
                text.trim()
            ),
        )),
    }
}

pub(super) fn sync_text(sync: &MusicSync) -> String {
    match sync {
        MusicSync::Immediate => "immediate".to_owned(),
        MusicSync::NextBeat => "next_beat".to_owned(),
        MusicSync::NextBar => "next_bar".to_owned(),
        MusicSync::NextCue { name } => format!("next_cue {name}"),
        MusicSync::ExitCue => "exit_cue".to_owned(),
    }
}

/// An event without voices of its own holds no timeline: the runtime refuses one.
pub(super) fn may_hold_timeline(event: &AudioEventDefinition) -> Result<(), Diagnostic> {
    if holds_voices(&event.instrument) {
        return Ok(());
    }
    Err(error(
        "timeline",
        format!(
            "A {} instrument holds no timeline of its own.",
            instrument_kind(&event.instrument)
        ),
    ))
}

/// Whether the event plays a clip timeline of its own to transition within, as
/// the runtime's private `Instrument::has_clip_timeline` says. A test holds the
/// two together.
pub(super) fn plays_own_clips(instrument: &Instrument) -> bool {
    match instrument {
        Instrument::Layered { layers } => layers.iter().all(|layer| layer.event.is_none()),
        Instrument::Multi {
            events,
            selection,
            sequence,
            ..
        } => {
            let continuous = *selection == SelectionMode::Sequential
                && matches!(
                    sequence,
                    Some(SequenceSettings {
                        mode: SequenceMode::Continuous,
                        ..
                    })
                );
            events.is_empty() && !continuous
        }
        Instrument::Single { .. } | Instrument::Programmer { .. } => true,
        _ => false,
    }
}

/// What the runtime would say to the event as it stands, or nothing. The author
/// reads it at once, and the save refuses for the same reason.
pub(super) fn refusal(event: &AudioEventDefinition) -> String {
    event
        .validate()
        .err()
        .map_or_else(String::new, |reason| reason.to_string())
}
