//! What the bus bindings page reads: the file's table, what it names that the mix
//! lacks, what other documents say of its parameters, and the game's own table.

use acacia_audio::{
    AudioInspection, AudioLiveEdit, AutomationTarget, ParameterDefinition, ParameterFlags,
    ParameterKind,
};

use super::bus_bindings::{knows_bus, shape_text, target_problem};
use super::console::MixSource;
use super::hdr::NO_GAME;
use acacia_audio_session_editor::catalog::load_mixer;

pub(super) fn target_text(target: &AutomationTarget) -> String {
    match target {
        AutomationTarget::BusVolume { bus } => format!("volume of {bus}"),
        AutomationTarget::BusSendLevel { bus, target_bus } => {
            format!("send from {bus} to {target_bus}")
        }
        AutomationTarget::BusEffectParam { bus, slot, index } => {
            format!("effect {slot} parameter {index} of {bus}")
        }
        other => format!("{other:?}"),
    }
}

fn kind_text(kind: &ParameterKind) -> String {
    match kind {
        ParameterKind::Continuous { min, max, default } => {
            format!("continuous from {min} to {max}, default {default}")
        }
        ParameterKind::Discrete { min, max, default } => {
            format!("discrete from {min} to {max}, default {default}, as written")
        }
        ParameterKind::Labeled { labels, default } => {
            format!(
                "labeled {}, default {default}, as written",
                labels.join(" ")
            )
        }
    }
}

/// The table the file declares, or why the file does not load.
pub fn bindings_text(text: &str) -> String {
    let table = match load_mixer(text) {
        Ok(config) => config.bus_bindings,
        Err(problem) => return problem,
    };
    let mut lines = vec!["Global parameters:".to_string()];
    lines.extend(
        table
            .parameters
            .iter()
            .map(|parameter| format!("{}: {}", parameter.name, kind_text(&parameter.kind))),
    );
    lines.push("Bindings:".to_string());
    lines.extend(table.bindings.iter().enumerate().map(|(index, binding)| {
        let points = binding
            .points()
            .iter()
            .map(|(at, value)| format!("{at}={value}"))
            .collect::<Vec<_>>()
            .join(", ");
        let shape = shape_text(binding.shape).unwrap_or_default();
        format!(
            "{index}. {} drives the {}: {points} {shape}",
            binding.parameter,
            target_text(&binding.target)
        )
    }));
    lines.push("Meters:".to_string());
    lines.extend(table.meters.iter().enumerate().map(|(index, meter)| {
        format!(
            "{index}. {} feeds {}: attack {} ms, release {} ms",
            meter.bus, meter.parameter, meter.envelope.attack_ms, meter.envelope.release_ms
        )
    }));
    lines.join("\n")
}

/// What the table names that the mixer does not hold. The file loads anyway: a
/// row the mix cannot run reports its own error and the rest keep working.
pub fn binding_problems(text: &str) -> Vec<String> {
    let Ok(config) = load_mixer(text) else {
        return Vec::new();
    };
    let table = &config.bus_bindings;
    let mut problems = Vec::new();
    for (index, binding) in table.bindings.iter().enumerate() {
        if let Some(problem) = target_problem(text, &config, &binding.target) {
            problems.push(format!("Binding {index}: {problem}"));
        }
    }
    for (index, meter) in table.meters.iter().enumerate() {
        if !knows_bus(&config, &meter.bus) {
            problems.push(format!(
                "Meter {index}: The mixer declares no bus '{}'.",
                meter.bus
            ));
        }
    }
    problems
}

/// A global `parameter` another document declares differently from `declared`,
/// which the game would refuse. Each of `others` is its place and its definition.
pub fn global_conflicts(
    declared: &[ParameterDefinition],
    others: &[(String, ParameterDefinition)],
) -> Vec<String> {
    others
        .iter()
        .filter(|(_, other)| other.flags.contains(ParameterFlags::GLOBAL))
        .filter(|(_, other)| {
            declared
                .iter()
                .any(|own| own.name == other.name && own != other)
        })
        .map(|(place, other)| {
            format!(
                "Parameter '{}' differs from the one {place} declares: conflicting global \
                 parameter definitions.",
                other.name
            )
        })
        .collect()
}

/// Send the file's table to the game, whose refusal comes back as the error.
pub fn send_bindings(source: &dyn MixSource, text: &str) -> Result<(), String> {
    let table = load_mixer(text)?.bus_bindings;
    source.update();
    source.observation().ok_or(NO_GAME)?;
    let edit: AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "sync",
        "edit": { "operation": "set_bus_bindings", "bindings": table },
    }))
    .map_err(|error| error.to_string())?;
    source.send(edit)?;
    source.update();
    source.refusal().map_or(Ok(()), Err)
}

/// What the game's table reads now, row by row.
pub fn live_bindings_text(mix: &AudioInspection) -> String {
    let Some(sync) = &mix.sync else {
        return "The game reports no game syncs.".to_string();
    };
    let mut lines = vec!["In the game:".to_string()];
    lines.extend(sync.bus_bindings.iter().map(|row| {
        let reads = match (&row.error, row.value) {
            (Some(error), _) => error.clone(),
            (None, Some(value)) => format!("writes {value}"),
            (None, None) => "writes nothing yet".to_string(),
        };
        format!(
            "{} drives the {}: {reads}",
            row.parameter,
            target_text(&row.target)
        )
    }));
    lines.extend(sync.bus_meters.iter().map(|row| {
        let reads = match (&row.error, row.level_db) {
            (Some(error), _) => error.clone(),
            (None, Some(level)) => format!("reads {level:.1} dB"),
            (None, None) => "reads nothing yet".to_string(),
        };
        format!("{} feeds {}: {reads}", row.bus, row.parameter)
    }));
    lines.join("\n")
}
