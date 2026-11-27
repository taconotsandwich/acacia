//! The nested, command, snapshot and programmer instruments, as plain edits
//! over the event's definition, and what the runtime holds them to.

use std::collections::BTreeMap;

use acacia_audio::{AudioEventDefinition, EventCommand, Fade, Instrument};

use acacia_audio_session_editor::document::{Diagnostic, PanelHost};

use super::fields::{error, fade_text, number, parse_fade, show_part};

pub(super) const NESTED_EVENT: &str = "nested-event";
pub(super) const NESTED_PARAMETERS: &str = "nested-parameters";
pub(super) const NESTED_INHERIT_PARAMETERS: &str = "nested-inherit-parameters";
pub(super) const NESTED_INHERIT_BUS: &str = "nested-inherit-bus";
pub(super) const COMMAND_START: &str = "command-start";
pub(super) const COMMAND_STOP: &str = "command-stop";
pub(super) const COMMAND_SET: &str = "command-set";
pub(super) const COMMAND_SET_GLOBAL: &str = "command-set-global";
pub(super) const COMMAND_EVENT: &str = "command-event";
pub(super) const COMMAND_PARAMETER: &str = "command-parameter";
pub(super) const COMMAND_VALUE: &str = "command-value";
pub(super) const COMMAND_FADE: &str = "command-fade";
pub(super) const COMMAND_PARAMETERS: &str = "command-parameters";
pub(super) const SNAPSHOT_REFERENCE: &str = "snapshot-reference";
pub(super) const SNAPSHOT_DURATION: &str = "snapshot-duration";
pub(super) const PROGRAMMER_NAME: &str = "programmer-name";

const NESTED_PART: &str = "instrument-part-nested";
const NESTED_INHERITS: &str = "nested-inherits";
const COMMAND_PART: &str = "instrument-part-command";
const COMMAND_KIND: &str = "command-kind";
const COMMAND_EVENT_PART: &str = "command-part-event";
const COMMAND_PARAMETER_PART: &str = "command-part-parameter";
const COMMAND_FADE_PART: &str = "command-part-fade";
const COMMAND_PARAMETERS_PART: &str = "command-part-parameters";
const SNAPSHOT_PART: &str = "instrument-part-snapshot";
const PROGRAMMER_PART: &str = "instrument-part-programmer";

/// What the runtime holds this instrument to, in the panel's words.
pub(super) fn restriction(instrument: &Instrument) -> &'static str {
    match instrument {
        Instrument::Nested { .. } => {
            "Plays another event, and holds no voices: no sends, effects, modulators or timeline. At most 64 parameter overrides, and never itself."
        }
        Instrument::Command { .. } => {
            "Runs one command, and holds no voices: no sends, effects, modulators or timeline."
        }
        Instrument::Snapshot { .. } => {
            "Holds a mix snapshot, and no voices: no sends, effects, modulators or timeline. A duration is above zero; none holds until stopped."
        }
        Instrument::Programmer { .. } => {
            "Asks the game for its sound when it starts, and stays silent until it is answered."
        }
        Instrument::Switch(_) => {
            "Plays the event its parameter's label names, and holds no voices: no sends, effects, modulators or timeline. The Switch panel holds its cases."
        }
        _ => "",
    }
}

/// The empty instrument of a kind this module edits.
pub(super) fn new_variant(event: &AudioEventDefinition, kind: &str) -> Option<Instrument> {
    match kind {
        "nested" => Some(Instrument::Nested {
            event: String::new(),
            parameters: BTreeMap::new(),
            inherit_parameters: false,
            inherit_bus: false,
        }),
        "command" => Some(Instrument::Command {
            command: EventCommand::StartEvent {
                event: String::new(),
                parameters: BTreeMap::new(),
            },
        }),
        "snapshot" => Some(Instrument::Snapshot {
            snapshot: String::new(),
            duration_seconds: None,
        }),
        "programmer" => Some(Instrument::Programmer {
            name: event.name.clone(),
        }),
        _ => None,
    }
}

/// `name=value` rows, split by commas or lines.
pub(crate) fn parse_overrides(
    field: &str,
    text: &str,
) -> Result<BTreeMap<String, f32>, Diagnostic> {
    text.split([',', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (name, value) = part
                .split_once('=')
                .ok_or_else(|| error(field, format!("'{part}' is not <parameter>=<value>.")))?;
            Ok((name.trim().to_owned(), number(field, value)?))
        })
        .collect()
}

pub(crate) fn overrides_text(overrides: &BTreeMap<String, f32>) -> String {
    overrides
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The command `id` chooses, keeping what the current one shares with it.
fn command_of_kind(current: &EventCommand, id: &str) -> EventCommand {
    let event = match current {
        EventCommand::StartEvent { event, .. }
        | EventCommand::StopEvent { event, .. }
        | EventCommand::SetParameter { event, .. } => event.clone(),
        EventCommand::SetGlobalParameter { .. } => String::new(),
    };
    let (parameter, value) = match current {
        EventCommand::SetParameter {
            parameter, value, ..
        }
        | EventCommand::SetGlobalParameter { parameter, value } => (parameter.clone(), *value),
        _ => (String::new(), 0.0),
    };
    match id {
        COMMAND_START => EventCommand::StartEvent {
            event,
            parameters: BTreeMap::new(),
        },
        COMMAND_STOP => EventCommand::StopEvent {
            event,
            fade: Fade::NONE,
        },
        COMMAND_SET => EventCommand::SetParameter {
            event,
            parameter,
            value,
        },
        _ => EventCommand::SetGlobalParameter { parameter, value },
    }
}

/// The press of a button of this module, when `id` is one.
pub(super) fn apply_variant_click(
    event: &mut AudioEventDefinition,
    id: &str,
) -> Result<(), Diagnostic> {
    match (&mut event.instrument, id) {
        (
            Instrument::Nested {
                inherit_parameters, ..
            },
            NESTED_INHERIT_PARAMETERS,
        ) => *inherit_parameters = !*inherit_parameters,
        (Instrument::Nested { inherit_bus, .. }, NESTED_INHERIT_BUS) => {
            *inherit_bus = !*inherit_bus;
        }
        (
            Instrument::Command { command },
            COMMAND_START | COMMAND_STOP | COMMAND_SET | COMMAND_SET_GLOBAL,
        ) => *command = command_of_kind(command, id),
        _ => return Err(error("instrument", "This instrument has no such control.")),
    }
    Ok(())
}

fn set_command_field(command: &mut EventCommand, id: &str, text: &str) -> Result<(), Diagnostic> {
    match (command, id) {
        (
            EventCommand::StartEvent { event, .. }
            | EventCommand::StopEvent { event, .. }
            | EventCommand::SetParameter { event, .. },
            COMMAND_EVENT,
        ) => text.trim().clone_into(event),
        (
            EventCommand::SetParameter { parameter, .. }
            | EventCommand::SetGlobalParameter { parameter, .. },
            COMMAND_PARAMETER,
        ) => text.trim().clone_into(parameter),
        (
            EventCommand::SetParameter { value, .. }
            | EventCommand::SetGlobalParameter { value, .. },
            COMMAND_VALUE,
        ) => *value = number("command.value", text)?,
        (EventCommand::StopEvent { fade, .. }, COMMAND_FADE) => {
            *fade = parse_fade("command.fade", text)?;
        }
        (EventCommand::StartEvent { parameters, .. }, COMMAND_PARAMETERS) => {
            *parameters = parse_overrides("command.parameters", text)?;
        }
        _ => return Err(error("command", "This command has no such field.")),
    }
    Ok(())
}

/// The text of a field of this module, when `id` is one.
pub(super) fn apply_variant_text(
    instrument: &mut Instrument,
    id: &str,
    text: &str,
) -> Result<(), Diagnostic> {
    match (instrument, id) {
        (Instrument::Nested { event, .. }, NESTED_EVENT) => text.trim().clone_into(event),
        (Instrument::Nested { parameters, .. }, NESTED_PARAMETERS) => {
            *parameters = parse_overrides("parameters", text)?;
        }
        (
            Instrument::Command { command },
            COMMAND_EVENT | COMMAND_PARAMETER | COMMAND_VALUE | COMMAND_FADE | COMMAND_PARAMETERS,
        ) => set_command_field(command, id, text)?,
        (Instrument::Snapshot { snapshot, .. }, SNAPSHOT_REFERENCE) => {
            text.trim().clone_into(snapshot);
        }
        (
            Instrument::Snapshot {
                duration_seconds, ..
            },
            SNAPSHOT_DURATION,
        ) => {
            *duration_seconds = match text.trim() {
                "" => None,
                seconds => Some(number("duration_seconds", seconds)?),
            };
        }
        (Instrument::Programmer { name }, PROGRAMMER_NAME) => text.trim().clone_into(name),
        _ => return Err(error("instrument", "This instrument has no such field.")),
    }
    Ok(())
}

pub(crate) fn inherits_text(inherit_parameters: bool, inherit_bus: bool) -> &'static str {
    match (inherit_parameters, inherit_bus) {
        (false, false) => "keeps its own parameters and bus",
        (true, false) => "follows the parent's parameters, on its own bus",
        (false, true) => "keeps its own parameters, on the parent's bus",
        (true, true) => "follows the parent's parameters, on the parent's bus",
    }
}

fn show_command(host: &PanelHost<'_>, command: &EventCommand) -> Result<(), String> {
    let (kind, event, parameter, value, fade, parameters) = match command {
        EventCommand::StartEvent { event, parameters } => (
            "start event",
            Some(event),
            None,
            None,
            None,
            Some(parameters),
        ),
        EventCommand::StopEvent { event, fade } => {
            ("stop event", Some(event), None, None, Some(*fade), None)
        }
        EventCommand::SetParameter {
            event,
            parameter,
            value,
        } => (
            "set parameter",
            Some(event),
            Some(parameter),
            Some(*value),
            None,
            None,
        ),
        EventCommand::SetGlobalParameter { parameter, value } => (
            "set global parameter",
            None,
            Some(parameter),
            Some(*value),
            None,
            None,
        ),
    };
    host.set_text(COMMAND_KIND, kind)?;
    show_part(host, COMMAND_EVENT_PART, event.is_some())?;
    host.set_text(COMMAND_EVENT, event.map_or("", String::as_str))?;
    show_part(host, COMMAND_PARAMETER_PART, parameter.is_some())?;
    host.set_text(COMMAND_PARAMETER, parameter.map_or("", String::as_str))?;
    host.set_text(
        COMMAND_VALUE,
        &value.map_or_else(String::new, |value| value.to_string()),
    )?;
    show_part(host, COMMAND_FADE_PART, fade.is_some())?;
    host.set_text(COMMAND_FADE, &fade.map_or_else(String::new, fade_text))?;
    show_part(host, COMMAND_PARAMETERS_PART, parameters.is_some())?;
    host.set_text(
        COMMAND_PARAMETERS,
        &parameters.map_or_else(String::new, overrides_text),
    )
}

/// Show the parts of the panel this module edits.
pub(super) fn show_variant(host: &PanelHost<'_>, instrument: &Instrument) -> Result<(), String> {
    show_part(
        host,
        NESTED_PART,
        matches!(instrument, Instrument::Nested { .. }),
    )?;
    if let Instrument::Nested {
        event,
        parameters,
        inherit_parameters,
        inherit_bus,
    } = instrument
    {
        host.set_text(NESTED_EVENT, event)?;
        host.set_text(NESTED_PARAMETERS, &overrides_text(parameters))?;
        host.set_text(
            NESTED_INHERITS,
            inherits_text(*inherit_parameters, *inherit_bus),
        )?;
    }
    show_part(
        host,
        COMMAND_PART,
        matches!(instrument, Instrument::Command { .. }),
    )?;
    if let Instrument::Command { command } = instrument {
        show_command(host, command)?;
    }
    show_part(
        host,
        SNAPSHOT_PART,
        matches!(instrument, Instrument::Snapshot { .. }),
    )?;
    if let Instrument::Snapshot {
        snapshot,
        duration_seconds,
    } = instrument
    {
        host.set_text(SNAPSHOT_REFERENCE, snapshot)?;
        host.set_text(
            SNAPSHOT_DURATION,
            &duration_seconds.map_or_else(String::new, |seconds| seconds.to_string()),
        )?;
    }
    show_part(
        host,
        PROGRAMMER_PART,
        matches!(instrument, Instrument::Programmer { .. }),
    )?;
    if let Instrument::Programmer { name } = instrument {
        host.set_text(PROGRAMMER_NAME, name)?;
    }
    Ok(())
}
