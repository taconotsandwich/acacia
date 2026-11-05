//! The stingers an event's instrument holds: which event each named trigger layers
//! over the music, the boundary it waits for and how long it stays quiet after. The
//! runtime fires them; the rows only say what it reads.

use std::collections::BTreeSet;

use acacia_audio::event::{MusicSync, Stinger, StingerTable, Timeline};
use acacia_audio::{AudioEventDefinition, Instrument};
use acacia_editor_rs::UiAction;

use crate::document::{
    AudioPanel, Diagnostic, DocumentSession, PanelHost, action_text, audio_panel, document_check,
    parse_document,
};
use crate::event::{EVENT_DATA_TYPE, instrument_kind, referenced_asset};
use crate::sync::project_events;

use super::fields::{
    edit_event, error, holds_voices, number, parse_sync, refusal, rows, show_part, sync_text,
};

const ROWS: &str = "stinger-rows";
const NOTE: &str = "stinger-note";
const FIELDS: &str = "stinger-part-fields";
const ON_TIMELINE: &str = "timeline.stingers";
const ON_INSTRUMENT: &str = "instrument.stingers";

acacia_editor_rs::package_asset!("music/stinger.html");

audio_panel! {
    id: "acacia-audio.music.stinger",
    title: "Stingers",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/music/stinger.html",
    landmark: ROWS,
    order: 95,
    actions: &[ROWS],
    make: || Box::new(StingerPanel),
}

document_check!(EVENT_DATA_TYPE, check_stingers);

/// The table the event's instrument holds, with its field. A music container keeps
/// its own and an instrument with voices keeps one on its clip timeline; the runtime
/// refuses a timeline on the others.
pub(super) fn held_table(
    event: &AudioEventDefinition,
) -> Result<(&'static str, &StingerTable), Diagnostic> {
    match &event.instrument {
        Instrument::Playlist(playlist) => Ok((ON_INSTRUMENT, &playlist.stingers)),
        Instrument::MusicSwitch(music) => Ok((ON_INSTRUMENT, &music.stingers)),
        instrument if holds_voices(instrument) => Ok((ON_TIMELINE, &event.timeline.stingers)),
        instrument => Err(Diagnostic::error(
            None,
            format!(
                "A {} instrument holds no stinger table.",
                instrument_kind(instrument)
            ),
        )),
    }
}

/// `<trigger> -> <event>`, then any of `sync=<boundary>` and `dont_repeat=<seconds>`.
fn parse_row(field: &str, row: &str) -> Result<Stinger, Diagnostic> {
    let mut parts = row.split(',').map(str::trim);
    let head = parts.next().unwrap_or_default();
    let (trigger, event) = head
        .split_once("->")
        .ok_or_else(|| error(field, format!("'{row}' is not <trigger> -> <event>.")))?;
    let mut stinger = Stinger {
        trigger: trigger.trim().to_owned(),
        event: event.trim().to_owned(),
        sync: MusicSync::default(),
        dont_repeat_seconds: 0.0,
    };
    for part in parts {
        match part.split_once('=').map(|(key, value)| (key.trim(), value)) {
            Some(("sync", value)) => stinger.sync = parse_sync(field, value)?,
            Some(("dont_repeat", value)) => stinger.dont_repeat_seconds = number(field, value)?,
            _ => {
                return Err(error(
                    field,
                    format!("'{part}' is not sync=<boundary> or dont_repeat=<seconds>."),
                ));
            }
        }
    }
    Ok(stinger)
}

/// The rows as a table the runtime accepts, whatever else the event holds.
fn parse_table(field: &str, text: &str) -> Result<StingerTable, Diagnostic> {
    let entries = rows(text)
        .iter()
        .enumerate()
        .map(|(index, row)| parse_row(&format!("{field}.entries[{index}]"), row))
        .collect::<Result<Vec<_>, _>>()?;
    let timeline = Timeline {
        stingers: StingerTable { entries },
        ..Default::default()
    };
    timeline
        .validate()
        .map_err(|reason| error(field, reason.to_string()))?;
    Ok(timeline.stingers)
}

/// The text of the rows, replacing the table the instrument holds and nothing else.
pub(super) fn apply_rows(event: &mut AudioEventDefinition, text: &str) -> Result<(), Diagnostic> {
    let (field, _) = held_table(event)?;
    let table = parse_table(field, text)?;
    match &mut event.instrument {
        Instrument::Playlist(playlist) => playlist.stingers = table,
        Instrument::MusicSwitch(music) => music.stingers = table,
        _ => event.timeline.stingers = table,
    }
    Ok(())
}

/// The table as rows, leaving out what the runtime defaults.
pub(super) fn rows_text(table: &StingerTable) -> String {
    let row = |stinger: &Stinger| {
        let mut row = format!("{} -> {}", stinger.trigger, stinger.event);
        if stinger.sync != MusicSync::default() {
            row.push_str(&format!(", sync={}", sync_text(&stinger.sync)));
        }
        if stinger.dont_repeat_seconds != 0.0 {
            row.push_str(&format!(", dont_repeat={}", stinger.dont_repeat_seconds));
        }
        row
    };
    table.entries.iter().map(row).collect::<Vec<_>>().join("\n")
}

/// The triggers the saved events name. No document declares a trigger on its own and
/// game code posts plain names, so these are all the project knows, as Game Syncs
/// lists them.
pub(super) fn declared_triggers<'a>(
    events: impl Iterator<Item = &'a AudioEventDefinition>,
) -> BTreeSet<String> {
    events
        .filter_map(|event| held_table(event).ok())
        .flat_map(|(_, table)| &table.entries)
        .map(|stinger| stinger.trigger.clone())
        .collect()
}

/// What the event's table says that the project does not back. A new trigger is a
/// warning, since naming it here is the only way one comes to exist; a stinger with
/// nothing to play is an error. `unresolved` says why a reference names no event.
pub(super) fn stinger_problems(
    event: &AudioEventDefinition,
    declared: &BTreeSet<String>,
    unresolved: &dyn Fn(&str) -> Option<String>,
) -> Vec<Diagnostic> {
    let Ok((table_field, table)) = held_table(event) else {
        return Vec::new();
    };
    let known = declared
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let mut problems = Vec::new();
    for (index, stinger) in table.entries.iter().enumerate() {
        let trigger = &stinger.trigger;
        if !declared.contains(trigger) {
            let others = if known.is_empty() {
                String::new()
            } else {
                format!(" The project's triggers are {known}.")
            };
            problems.push(Diagnostic::warning(
                Some(&format!("{table_field}.entries[{index}].trigger")),
                format!("No saved event declares trigger '{trigger}'.{others}"),
            ));
        }
        if let Some(reason) = unresolved(&stinger.event) {
            problems.push(Diagnostic::error(
                Some(&format!("{table_field}.entries[{index}].event")),
                format!(
                    "Stinger '{trigger}' plays '{}', which {reason}.",
                    stinger.event
                ),
            ));
        }
    }
    problems
}

/// Why `reference` names no event of this project. A package or builtin key names
/// nothing in the project, and is the importer's to resolve.
fn unresolved(reference: &str) -> Option<String> {
    if reference.starts_with("pkg://") || reference.starts_with("builtin://") {
        return None;
    }
    let asset = match referenced_asset(reference) {
        Ok(Some(asset)) => asset,
        Ok(None) => return Some("names no asset in this project".to_owned()),
        Err(reason) => return Some(format!("could not be checked: {reason}")),
    };
    let reads = DocumentSession::open_asset(&asset.id, &asset.path).is_ok_and(|document| {
        document.data_type() == EVENT_DATA_TYPE && document.read::<AudioEventDefinition>().is_ok()
    });
    (!reads).then(|| format!("does not read as an audio event ({})", asset.path))
}

fn check_stingers(text: &str) -> Vec<Diagnostic> {
    // A document that does not read is the general check's to report.
    let Ok(event) = parse_document::<AudioEventDefinition>(text) else {
        return Vec::new();
    };
    if held_table(&event).map_or(true, |(_, table)| table.is_empty()) {
        return Vec::new();
    }
    match project_events() {
        Ok((events, _)) => {
            let declared = declared_triggers(events.iter().map(|(_, saved)| saved));
            stinger_problems(&event, &declared, &unresolved)
        }
        Err(reason) => vec![Diagnostic::error(
            None,
            format!("The stingers could not be checked: {reason}"),
        )],
    }
}

fn show_note(host: &PanelHost<'_>, event: &AudioEventDefinition) -> Result<(), String> {
    let note = match held_table(event) {
        Ok((field, _)) => format!(
            "This {} instrument keeps its stingers in {field}. {}",
            instrument_kind(&event.instrument),
            refusal(event)
        ),
        Err(refused) => refused.message,
    };
    host.set_text(NOTE, note.trim_end())
}

struct StingerPanel;

impl AudioPanel for StingerPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        let held = held_table(&event);
        show_part(host, FIELDS, held.is_ok())?;
        let text = held.map_or_else(|_| String::new(), |(_, table)| rows_text(table));
        host.set_text(ROWS, &text)?;
        show_note(host, &event)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let Some(text) = action_text(&action)? else {
            return Ok(());
        };
        match edit_event(host, |event| apply_rows(event, &text))? {
            // The field keeps what is being typed into it.
            Some(event) => show_note(host, &event),
            None => Ok(()),
        }
    }
}
