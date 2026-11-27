//! The concurrency groups a mixer declares: how many may play, who yields at the
//! limit, and how the rest duck. Which groups an event joins is the event's own.

use acacia_audio::{
    AudioConfig, AudioEventDefinition, ConcurrencyDucking, ConcurrencyRule, ConcurrencySettings,
    DuckingMode, FadeShape,
};
use acacia_audio_mixer::config::ConcurrencyGroupConfig;
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::plans::checked;
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::{FieldEdit, MIXER_SETTINGS_PATH};

const RULES: &str = "prevent_new, stop_oldest, stop_farthest_then_prevent_new, \
                     stop_farthest_then_oldest, stop_lowest_priority, stop_quietest or \
                     stop_lowest_priority_then_prevent_new";
const SHAPES: &str = "linear, ease_in, ease_out or s_curve";
const MODES: &str = "age, distance or priority";

/// The file's name for one of the settings' enums.
fn name_of(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

fn named<T: DeserializeOwned>(text: &str, kind: &str, names: &str) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(text.to_string()))
        .map_err(|_| format!("'{text}' is not {kind}: {names}."))
}

pub fn parse_rule(text: &str) -> Result<ConcurrencyRule, String> {
    named(text, "a concurrency rule", RULES)
}

pub fn parse_steal_shape(text: &str) -> Result<FadeShape, String> {
    named(text, "a fade shape", SHAPES)
}

pub fn parse_ducking_mode(text: &str) -> Result<DuckingMode, String> {
    named(text, "a ducking mode", MODES)
}

/// What the mixer declares for `name`, or what a new group starts from.
pub fn group_settings(config: &AudioConfig, name: &str) -> ConcurrencySettings {
    config
        .concurrency
        .iter()
        .find(|group| group.name == name)
        .map(|group| group.settings)
        .unwrap_or_default()
}

/// The tables a hand-written group leaves out, which an edit to one of their
/// values needs to exist first.
fn undeclared_tables(text: &str, index: usize) -> Result<Vec<FieldEdit>, String> {
    let path = format!("concurrency[{index}].settings");
    let root: toml::Table = toml::from_str(text).map_err(|error| error.to_string())?;
    let settings = root
        .get("concurrency")
        .and_then(toml::Value::as_array)
        .and_then(|groups| groups.get(index))
        .and_then(|group| group.get("settings"))
        .and_then(toml::Value::as_table);
    let Some(settings) = settings else {
        return Ok(vec![FieldEdit::set(path, "{}")]);
    };
    Ok(["steal_fade", "ducking"]
        .into_iter()
        .filter(|key| !settings.get(*key).is_some_and(toml::Value::is_table))
        .map(|key| FieldEdit::set(format!("{path}.{key}"), "{}"))
        .collect())
}

/// Give the group `name` these settings, declaring it if the mixer does not. One
/// undo step, however many values it takes.
pub fn plan_set_group(
    text: &str,
    name: &str,
    settings: ConcurrencySettings,
) -> Result<Vec<FieldEdit>, String> {
    let mut config = load_mixer(text)?;
    let declared = config
        .concurrency
        .iter()
        .position(|group| group.name == name);
    let index = declared.unwrap_or(config.concurrency.len());
    let group = ConcurrencyGroupConfig {
        name: name.to_string(),
        settings,
    };
    let mut edits = Vec::new();
    match declared {
        Some(index) => {
            config.concurrency[index] = group;
            edits.extend(undeclared_tables(text, index)?);
        }
        None => {
            config.concurrency.push(group);
            edits.push(FieldEdit::Add {
                path: "concurrency".into(),
            });
            edits.push(FieldEdit::set(format!("concurrency[{index}].name"), name));
        }
    }
    checked(&config)?;
    let path = format!("concurrency[{index}].settings");
    let ducking = settings.ducking;
    for (key, value) in [
        ("max_count", settings.max_count.to_string()),
        ("rule", name_of(settings.rule)),
        ("limit_to_owner", settings.limit_to_owner.to_string()),
        ("retrigger_seconds", settings.retrigger_seconds.to_string()),
        (
            "steal_fade.seconds",
            settings.steal_fade.seconds.to_string(),
        ),
        ("steal_fade.shape", name_of(settings.steal_fade.shape)),
        ("ducking.volume_scale", ducking.volume_scale.to_string()),
        ("ducking.mode", name_of(ducking.mode)),
        ("ducking.attack_seconds", ducking.attack_seconds.to_string()),
        (
            "ducking.recovery_seconds",
            ducking.recovery_seconds.to_string(),
        ),
        ("ducking.can_recover", ducking.can_recover.to_string()),
    ] {
        edits.push(FieldEdit::set(format!("{path}.{key}"), value));
    }
    Ok(edits)
}

/// Take the group `name` out of the mixer. An event that still joins it shows as
/// a problem, because the group is what it would name.
pub fn plan_remove_group(text: &str, name: &str) -> Result<Vec<FieldEdit>, String> {
    let config = load_mixer(text)?;
    let index = config
        .concurrency
        .iter()
        .position(|group| group.name == name)
        .ok_or_else(|| format!("The mixer declares no concurrency group '{name}'."))?;
    Ok(vec![FieldEdit::Remove {
        path: "concurrency".into(),
        index,
    }])
}

fn describe(group: &ConcurrencyGroupConfig) -> String {
    let settings = group.settings;
    let mut parts = vec![format!(
        "at most {}, {}",
        settings.max_count,
        name_of(settings.rule)
    )];
    if settings.limit_to_owner {
        parts.push("per owner".to_string());
    }
    if settings.retrigger_seconds > 0.0 {
        parts.push(format!("retrigger {} s", settings.retrigger_seconds));
    }
    if settings.steal_fade.seconds > 0.0 {
        parts.push(format!(
            "steal fade {} s {}",
            settings.steal_fade.seconds,
            name_of(settings.steal_fade.shape)
        ));
    }
    let ducking = settings.ducking;
    if ducking != ConcurrencyDucking::default() {
        parts.push(format!(
            "ducks by {} on {}, attack {} s, recovery {} s{}",
            ducking.volume_scale,
            name_of(ducking.mode),
            ducking.attack_seconds,
            ducking.recovery_seconds,
            if ducking.can_recover {
                ""
            } else {
                ", no recovery"
            },
        ));
    }
    format!("{}: {}", group.name, parts.join(", "))
}

pub fn groups_text(text: &str) -> String {
    let config = match load_mixer(text) {
        Ok(config) => config,
        Err(problem) => return problem,
    };
    if config.concurrency.is_empty() {
        return "No concurrency groups.".to_string();
    }
    config
        .concurrency
        .iter()
        .map(describe)
        .collect::<Vec<_>>()
        .join("\n")
}

/// What an event's groups conflict with: a group no settings declare refuses to
/// play, and a group smaller than the event's limit makes that limit unreachable.
/// Each comes with the index of the group in the event.
pub fn event_group_problems(
    event: &AudioEventDefinition,
    groups: &[ConcurrencyGroupConfig],
) -> Vec<(usize, String)> {
    let mut problems = Vec::new();
    for (index, name) in event.concurrency.iter().enumerate() {
        match groups.iter().find(|group| &group.name == name) {
            None => problems.push((
                index,
                format!(
                    "'{name}' has no settings in {MIXER_SETTINGS_PATH}, so the event refuses to \
                     play until a script sets the group up."
                ),
            )),
            Some(group)
                if !group.settings.limit_to_owner
                    && u32::from(event.max_instances) > group.settings.max_count =>
            {
                problems.push((
                    index,
                    format!(
                        "A limit of {} cannot be reached in '{name}', which holds {}.",
                        event.max_instances, group.settings.max_count
                    ),
                ));
            }
            Some(_) => {}
        }
    }
    problems
}

/// What saves and plays but works against itself: settings of one group that
/// cancel each other, and groups and events that do not meet. `events` holds the
/// project's events with their paths.
pub fn group_problems(
    config: &AudioConfig,
    events: &[(String, AudioEventDefinition)],
) -> Vec<String> {
    let mut problems = Vec::new();
    for group in &config.concurrency {
        let name = &group.name;
        let settings = group.settings;
        let ducking = settings.ducking;
        if settings.max_count > config.virtual_voices {
            problems.push(format!(
                "'{name}' allows {}, above the {} voices the engine runs, so it never reaches \
                 its limit.",
                settings.max_count, config.virtual_voices
            ));
        }
        if settings.rule == ConcurrencyRule::PreventNew && settings.steal_fade.seconds > 0.0 {
            problems.push(format!(
                "'{name}' prevents new members, so nothing is stolen and its steal fade never \
                 runs."
            ));
        }
        if ducking.volume_scale < 1.0 && settings.max_count == 1 {
            problems.push(format!(
                "'{name}' ducks but holds one member, so there is nothing to duck."
            ));
        }
        if ducking.volume_scale >= 1.0
            && (ducking.attack_seconds > 0.0 || ducking.recovery_seconds > 0.0)
        {
            problems.push(format!(
                "'{name}' has ducking times but a volume scale of 1, so nothing ducks."
            ));
        }
        if !ducking.can_recover && ducking.recovery_seconds > 0.0 {
            problems.push(format!(
                "'{name}' never recovers, so its recovery time never runs."
            ));
        }
        if !events
            .iter()
            .any(|(_, event)| event.concurrency.contains(name))
        {
            problems.push(format!(
                "No event joins '{name}', so only a script's voices can."
            ));
        }
    }
    for (path, event) in events {
        for (_, problem) in event_group_problems(event, &config.concurrency) {
            problems.push(format!("{path}: {problem}"));
        }
    }
    problems
}
