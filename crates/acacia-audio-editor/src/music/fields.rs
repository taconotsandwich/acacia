//! What the music panels share: how a field's text reads and shows, and how an
//! edit reaches the document. Tables are rows of text, one element per line, so
//! an edit stays one field.

use acacia_audio::event::{MusicSync, SequenceMode, SequenceSettings};
use acacia_audio::{
    AudioEventDefinition, Fade, FadeShape, Instrument, Quantization, SelectionMode,
};

use crate::document::{Diagnostic, PanelHost};
use crate::event::instrument_kind;

pub(super) fn error(field: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::error(Some(field), message)
}

/// The non-empty lines of a table field, trimmed.
pub(super) fn rows(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|row| !row.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A row's first word, and the rest of it.
pub(super) fn first_word(row: &str) -> (&str, &str) {
    let row = row.trim();
    row.split_once(char::is_whitespace)
        .map_or((row, ""), |(word, rest)| (word, rest.trim()))
}

/// A finite number. The runtime refuses the others, and TOML would keep them.
pub(super) fn number(field: &str, text: &str) -> Result<f32, Diagnostic> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| error(field, format!("'{}' is not a number.", text.trim())))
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

/// `<seconds> [shape]`. An empty field is no fade.
pub(super) fn parse_fade(field: &str, text: &str) -> Result<Fade, Diagnostic> {
    let mut words = text.split_whitespace();
    let Some(seconds) = words.next() else {
        return Ok(Fade::NONE);
    };
    let seconds = number(field, seconds)?;
    if seconds < 0.0 {
        return Err(error(field, "A fade cannot take negative time."));
    }
    let shape = match words.next() {
        None | Some("linear") => FadeShape::Linear,
        Some("ease_in") => FadeShape::EaseIn,
        Some("ease_out") => FadeShape::EaseOut,
        Some("s_curve") => FadeShape::SCurve,
        Some(other) => {
            return Err(error(
                field,
                format!("'{other}' is not linear, ease_in, ease_out or s_curve."),
            ));
        }
    };
    if words.next().is_some() {
        return Err(error(field, "A fade is its seconds, then its shape."));
    }
    Ok(Fade { seconds, shape })
}

pub(super) fn fade_text(fade: Fade) -> String {
    let shape = match fade.shape {
        FadeShape::Linear => "linear",
        FadeShape::EaseIn => "ease_in",
        FadeShape::EaseOut => "ease_out",
        FadeShape::SCurve => "s_curve",
    };
    format!("{} {shape}", fade.seconds)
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

/// Whether events of this instrument start voices of their own. The runtime
/// refuses a timeline on the others.
pub(super) fn holds_voices(instrument: &Instrument) -> bool {
    matches!(
        instrument,
        Instrument::Single { .. }
            | Instrument::Multi { .. }
            | Instrument::Scatterer { .. }
            | Instrument::Layered { .. }
            | Instrument::Programmer { .. }
    )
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

/// Stage `edit` on the event, or report why it was refused and leave the event
/// as it was. The event comes back only when it changed hands.
pub(super) fn edit_event(
    host: &mut PanelHost<'_>,
    edit: impl FnOnce(&mut AudioEventDefinition) -> Result<(), Diagnostic>,
) -> Result<Option<AudioEventDefinition>, String> {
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
pub(super) fn show_part(host: &PanelHost<'_>, id: &str, visible: bool) -> Result<(), String> {
    let element = host
        .presentation
        .find_element(id)?
        .ok_or_else(|| format!("The panel document has no element '{id}'"))?;
    host.presentation.set_visible(element, visible)?;
    Ok(())
}
