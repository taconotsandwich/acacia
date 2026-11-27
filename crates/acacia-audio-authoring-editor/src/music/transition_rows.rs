//! A transition as a row of text: its name and where it goes, then whatever
//! differs from the runtime's defaults.
//!
//! `<name> -> marker <name>`, `region <name>` or `event <reference>`, followed by
//! any of `offset=<seconds>`, `at=<quantization>`, `from=<region>`,
//! `when=<parameter> <low>..<high>`, `automatic`, `fade=<seconds> [shape]`,
//! `late=keep_deadline`, `via=<clip>` and `bridge=<seconds>`, and for an event
//! `marker=<name>` and `sync=<sync>`.

use acacia_audio::{
    EventLayer, EventTransition, Fade, Quantization, TransitionCondition, TransitionDestination,
    TransitionLatePolicy,
};
use acacia_audio_event_model::stinger::MusicSync;

use acacia_audio_session_editor::document::Diagnostic;

use super::fields::{
    double, error, fade_text, first_word, parse_fade, parse_quantization, parse_sync,
    quantization_text, rows, span, sync_text,
};

const FIELD: &str = "timeline.transitions";

/// What a transition fades by when its document does not say, as the runtime's
/// private default has it. A test holds the two together.
fn default_fade() -> Fade {
    Fade::linear(0.002)
}

fn parse_destination(row: &str, text: &str) -> Result<TransitionDestination, Diagnostic> {
    let (kind, target) = first_word(text);
    let name = target.to_owned();
    match kind {
        "marker" => Ok(TransitionDestination::Marker {
            name,
            offset_seconds: 0.0,
        }),
        "region" => Ok(TransitionDestination::Region {
            name,
            offset_seconds: 0.0,
        }),
        "event" => Ok(TransitionDestination::Event {
            event: name,
            marker: None,
            offset_seconds: 0.0,
            sync: MusicSync::default(),
        }),
        _ => Err(error(
            FIELD,
            format!("'{row}' goes to no marker, region or event."),
        )),
    }
}

fn parse_condition(text: &str) -> Result<TransitionCondition, Diagnostic> {
    let (parameter, range) = text
        .trim()
        .rsplit_once(char::is_whitespace)
        .ok_or_else(|| error(FIELD, format!("'{text}' is not <parameter> <low>..<high>.")))?;
    let (min, max) = span(FIELD, range)?;
    Ok(TransitionCondition {
        parameter: parameter.trim().to_owned(),
        min,
        max,
    })
}

fn parse_late(text: &str) -> Result<TransitionLatePolicy, Diagnostic> {
    match text {
        "wait_for_ready" => Ok(TransitionLatePolicy::WaitForReady),
        "keep_deadline" => Ok(TransitionLatePolicy::KeepDeadline),
        other => Err(error(
            FIELD,
            format!("'{other}' is not wait_for_ready or keep_deadline."),
        )),
    }
}

/// Read one row. What the row does not show of a bridge clip's layer stays as
/// `kept` has it.
fn parse_row(row: &str, kept: Option<&EventTransition>) -> Result<EventTransition, Diagnostic> {
    let mut parts = row.split(',').map(str::trim);
    let head = parts.next().unwrap_or_default();
    let (name, destination) = head
        .split_once("->")
        .ok_or_else(|| error(FIELD, format!("'{row}' is not <name> -> <destination>.")))?;
    let mut transition = EventTransition {
        name: name.trim().to_owned(),
        destination: parse_destination(row, destination)?,
        instrument: None,
        bridge_seconds: None,
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization: Quantization::Immediate,
        fade: default_fade(),
        late_policy: TransitionLatePolicy::default(),
    };
    let unknown = |part: &str| error(FIELD, format!("'{part}' is not a transition's setting."));
    for part in parts {
        if part == "automatic" {
            transition.automatic = true;
            continue;
        }
        let Some((key, value)) = part.split_once('=') else {
            return Err(unknown(part));
        };
        let value = value.trim();
        match (key.trim(), &mut transition.destination) {
            ("offset", TransitionDestination::Marker { offset_seconds, .. })
            | ("offset", TransitionDestination::Region { offset_seconds, .. })
            | ("offset", TransitionDestination::Event { offset_seconds, .. }) => {
                *offset_seconds = double(FIELD, value)?;
            }
            ("marker", TransitionDestination::Event { marker, .. }) => {
                *marker = Some(value.to_owned());
            }
            ("sync", TransitionDestination::Event { sync, .. }) => {
                *sync = parse_sync(FIELD, value)?;
            }
            ("at", _) => transition.quantization = parse_quantization(FIELD, value)?,
            ("from", _) => transition.source_region = Some(value.to_owned()),
            ("when", _) => transition.conditions.push(parse_condition(value)?),
            ("fade", _) => transition.fade = parse_fade(FIELD, value)?,
            ("late", _) => transition.late_policy = parse_late(value)?,
            ("bridge", _) => transition.bridge_seconds = Some(double(FIELD, value)?),
            ("via", _) => {
                transition.instrument = Some(EventLayer {
                    clip: value.to_owned(),
                    ..kept
                        .and_then(|kept| kept.instrument.clone())
                        .unwrap_or_default()
                });
            }
            _ => return Err(unknown(part)),
        }
    }
    Ok(transition)
}

/// Read the rows over the transitions the document already has. A row keeps what
/// it cannot show from the transition of its name, or, when that name is new, the
/// one in its place whose own name no row carries on: that is a rename.
pub(super) fn parse_transitions(
    text: &str,
    previous: &[EventTransition],
) -> Result<Vec<EventTransition>, Diagnostic> {
    let rows = rows(text);
    let name_of =
        |row: &str| -> String { row.split("->").next().unwrap_or_default().trim().to_owned() };
    let names: Vec<String> = rows.iter().map(|row| name_of(row)).collect();
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let kept = previous
                .iter()
                .find(|transition| transition.name == names[index])
                .or_else(|| {
                    previous
                        .get(index)
                        .filter(|transition| !names.contains(&transition.name))
                });
            parse_row(row, kept)
        })
        .collect()
}

fn destination_text(row: &mut String, destination: &TransitionDestination) {
    let offset = match destination {
        TransitionDestination::Marker {
            name,
            offset_seconds,
        } => {
            row.push_str(&format!("marker {name}"));
            *offset_seconds
        }
        TransitionDestination::Region {
            name,
            offset_seconds,
        } => {
            row.push_str(&format!("region {name}"));
            *offset_seconds
        }
        TransitionDestination::Event {
            event,
            marker,
            offset_seconds,
            sync,
        } => {
            row.push_str(&format!("event {event}"));
            if let Some(marker) = marker {
                row.push_str(&format!(", marker={marker}"));
            }
            if *sync != MusicSync::default() {
                row.push_str(&format!(", sync={}", sync_text(sync)));
            }
            *offset_seconds
        }
    };
    if offset != 0.0 {
        row.push_str(&format!(", offset={offset}"));
    }
}

fn transition_row(transition: &EventTransition) -> Result<String, String> {
    let mut row = format!("{} -> ", transition.name);
    destination_text(&mut row, &transition.destination);
    if transition.quantization != Quantization::Immediate {
        let at = quantization_text(transition.quantization)?;
        row.push_str(&format!(", at={at}"));
    }
    if let Some(region) = &transition.source_region {
        row.push_str(&format!(", from={region}"));
    }
    for condition in &transition.conditions {
        row.push_str(&format!(
            ", when={} {}..{}",
            condition.parameter, condition.min, condition.max
        ));
    }
    if transition.automatic {
        row.push_str(", automatic");
    }
    if transition.fade != default_fade() {
        row.push_str(&format!(", fade={}", fade_text(transition.fade)));
    }
    if transition.late_policy == TransitionLatePolicy::KeepDeadline {
        row.push_str(", late=keep_deadline");
    }
    if let Some(instrument) = &transition.instrument {
        row.push_str(&format!(", via={}", instrument.clip));
    }
    if let Some(bridge) = transition.bridge_seconds {
        row.push_str(&format!(", bridge={bridge}"));
    }
    Ok(row)
}

pub(super) fn transitions_text(transitions: &[EventTransition]) -> Result<String, String> {
    let rows = transitions
        .iter()
        .map(transition_row)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows.join("\n"))
}
