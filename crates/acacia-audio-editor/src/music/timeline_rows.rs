//! The timeline's tables as rows of text.

use std::collections::BTreeMap;

use acacia_audio::{EventCommand, Fade, Marker, Region, TimelineAction};

use acacia_audio_session_editor::document::Diagnostic;

use super::fields::{error, fade_text, first_word, number, parse_fade, rows, span};

const MARKERS: &str = "timeline.markers";
const REGIONS: &str = "timeline.regions";
const LOOP: &str = "timeline.loop_region";
const ACTIONS: &str = "timeline.actions";

/// `<seconds> <name>`, one per line, in the document's order: a marker's index
/// is what its notices carry.
pub(super) fn parse_markers(text: &str) -> Result<Vec<Marker>, Diagnostic> {
    rows(text)
        .iter()
        .map(|row| {
            let (position, name) = first_word(row);
            if name.is_empty() {
                return Err(error(MARKERS, format!("'{row}' is not <seconds> <name>.")));
            }
            Ok(Marker {
                name: name.to_owned(),
                position_seconds: number(MARKERS, position)?,
            })
        })
        .collect()
}

pub(super) fn markers_text(markers: &[Marker]) -> String {
    markers
        .iter()
        .map(|marker| format!("{} {}", marker.position_seconds, marker.name))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `<start>..<end> [name]`.
fn parse_region(field: &str, row: &str) -> Result<Region, Diagnostic> {
    let (edges, name) = first_word(row);
    let (start, end) = span(field, edges)?;
    Ok(Region {
        name: name.to_owned(),
        start,
        end,
    })
}

fn region_row(region: &Region) -> String {
    format!("{}..{} {}", region.start, region.end, region.name)
        .trim_end()
        .to_owned()
}

pub(super) fn parse_regions(text: &str) -> Result<Vec<Region>, Diagnostic> {
    rows(text)
        .iter()
        .map(|row| parse_region(REGIONS, row))
        .collect()
}

pub(super) fn regions_text(regions: &[Region]) -> String {
    regions
        .iter()
        .map(region_row)
        .collect::<Vec<_>>()
        .join("\n")
}

/// One region's row. An empty field is no loop.
pub(super) fn parse_loop(text: &str) -> Result<Option<Region>, Diagnostic> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    parse_region(LOOP, text).map(Some)
}

pub(super) fn loop_text(region: Option<&Region>) -> String {
    region.map_or_else(String::new, region_row)
}

/// `<parameter>=<value>`.
fn assignment(text: &str) -> Result<(String, f32), Diagnostic> {
    let (parameter, value) = text
        .split_once('=')
        .ok_or_else(|| error(ACTIONS, format!("'{text}' is not <parameter>=<value>.")))?;
    Ok((parameter.trim().to_owned(), number(ACTIONS, value)?))
}

fn parse_command(row: &str, text: &str) -> Result<EventCommand, Diagnostic> {
    let mut parts = text.split(',').map(str::trim);
    let (verb, target) = first_word(parts.next().unwrap_or_default());
    let event = target.to_owned();
    let rest: Vec<&str> = parts.collect();
    let refused = || {
        error(
            ACTIONS,
            format!(
                "'{row}' is not <seconds> start <event>, stop <event>, set <event>, <parameter>=<value> or global <parameter>=<value>."
            ),
        )
    };
    match (verb, rest.as_slice()) {
        ("start", overrides) if !event.is_empty() => Ok(EventCommand::StartEvent {
            event,
            parameters: overrides
                .iter()
                .map(|part| assignment(part))
                .collect::<Result<BTreeMap<_, _>, _>>()?,
        }),
        ("stop", []) if !event.is_empty() => Ok(EventCommand::StopEvent {
            event,
            fade: Fade::default(),
        }),
        ("stop", [fade]) if !event.is_empty() => Ok(EventCommand::StopEvent {
            event,
            fade: parse_fade(ACTIONS, fade.strip_prefix("fade=").ok_or_else(refused)?)?,
        }),
        ("set", [value]) if !event.is_empty() => {
            let (parameter, value) = assignment(value)?;
            Ok(EventCommand::SetParameter {
                event,
                parameter,
                value,
            })
        }
        ("global", []) if !event.is_empty() => {
            let (parameter, value) = assignment(&event)?;
            Ok(EventCommand::SetGlobalParameter { parameter, value })
        }
        _ => Err(refused()),
    }
}

/// `<seconds> <command>`, one per line. The runtime takes them by position, and
/// those at one position keep the order they were written in.
pub(super) fn parse_actions(text: &str) -> Result<Vec<TimelineAction>, Diagnostic> {
    let mut actions = rows(text)
        .iter()
        .map(|row| {
            let (position, command) = first_word(row);
            Ok(TimelineAction {
                position_seconds: number(ACTIONS, position)?,
                command: parse_command(row, command)?,
            })
        })
        .collect::<Result<Vec<_>, Diagnostic>>()?;
    actions.sort_by(|a, b| a.position_seconds.total_cmp(&b.position_seconds));
    Ok(actions)
}

fn command_text(command: &EventCommand) -> String {
    match command {
        EventCommand::StartEvent { event, parameters } => {
            let mut row = format!("start {event}");
            for (parameter, value) in parameters {
                row.push_str(&format!(", {parameter}={value}"));
            }
            row
        }
        EventCommand::StopEvent { event, fade } if *fade == Fade::default() => {
            format!("stop {event}")
        }
        EventCommand::StopEvent { event, fade } => {
            format!("stop {event}, fade={}", fade_text(*fade))
        }
        EventCommand::SetParameter {
            event,
            parameter,
            value,
        } => format!("set {event}, {parameter}={value}"),
        EventCommand::SetGlobalParameter { parameter, value } => {
            format!("global {parameter}={value}")
        }
    }
}

pub(super) fn actions_text(actions: &[TimelineAction]) -> String {
    actions
        .iter()
        .map(|action| {
            format!(
                "{} {}",
                action.position_seconds,
                command_text(&action.command)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
