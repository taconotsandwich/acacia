//! The parameter panel: what an event exposes to the game, with its range,
//! labels and scope.

use acacia_audio::{
    AudioEventDefinition, BuiltinParameter, Instrument, ParameterDefinition, ParameterFlags,
    ParameterKind,
};
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use crate::event::relabel_cases;
use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::{AudioPanel, PanelHost, action_text};

use super::write_event;

const LIST: &str = "sync-parameter-list";
const BUILTINS: &str = "sync-parameter-builtins";
const NAME: &str = "sync-parameter-name";
const KIND: &str = "sync-parameter-kind";
const MIN: &str = "sync-parameter-min";
const MAX: &str = "sync-parameter-max";
const DEFAULT: &str = "sync-parameter-default";
const LABELS: &str = "sync-parameter-labels";
const SCOPE: &str = "sync-parameter-scope";
const FLAGS: &str = "sync-parameter-flags";
const SET: &str = "sync-parameter-set";
const REMOVE: &str = "sync-parameter-remove";

/// The flags a parameter holds beyond its scope, as the flags field spells them.
const FLAG_NAMES: [(&str, ParameterFlags); 3] = [
    ("read_only", ParameterFlags::READ_ONLY),
    ("velocity", ParameterFlags::VELOCITY),
    ("hold_on_stop", ParameterFlags::HOLD_ON_STOP),
];

acacia_editor_rs::package_asset!("sync/parameters.html");

audio_panel! {
    id: "acacia-audio.sync.parameters",
    title: "Parameters",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/sync/parameters.html",
    landmark: LIST,
    order: 100,
    actions: &[NAME, KIND, MIN, MAX, DEFAULT, LABELS, SCOPE, FLAGS, SET, REMOVE],
    make: || Box::new(ParameterPanel { form: ParameterForm::fresh() }),
}

/// One parameter as the panel's fields hold it: text, until it is set.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ParameterForm {
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) min: String,
    pub(super) max: String,
    pub(super) default: String,
    /// One label per line.
    pub(super) labels: String,
    pub(super) scope: String,
    pub(super) flags: String,
}

impl ParameterForm {
    /// The fields of a parameter not yet named.
    fn fresh() -> Self {
        Self {
            name: String::new(),
            kind: "continuous".into(),
            min: "0".into(),
            max: "1".into(),
            default: "0".into(),
            labels: String::new(),
            scope: "instance".into(),
            flags: String::new(),
        }
    }

    pub(super) fn of(definition: &ParameterDefinition) -> Self {
        let (kind, min, max, default, labels) = match &definition.kind {
            ParameterKind::Continuous { min, max, default } => (
                "continuous",
                min.to_string(),
                max.to_string(),
                default.to_string(),
                String::new(),
            ),
            ParameterKind::Discrete { min, max, default } => (
                "discrete",
                min.to_string(),
                max.to_string(),
                default.to_string(),
                String::new(),
            ),
            ParameterKind::Labeled { labels, default } => (
                "labeled",
                String::new(),
                String::new(),
                labels.get(*default as usize).cloned().unwrap_or_default(),
                labels.join("\n"),
            ),
        };
        Self {
            name: definition.name.clone(),
            kind: kind.into(),
            min,
            max,
            default,
            labels,
            scope: scope_name(definition.flags).into(),
            flags: flag_names(definition.flags).join(" "),
        }
    }

    /// The parameter these fields describe, held to what the runtime accepts.
    pub(super) fn definition(&self) -> Result<ParameterDefinition, String> {
        let kind = match self.kind.trim() {
            "continuous" => ParameterKind::Continuous {
                min: number("Minimum", &self.min)?,
                max: number("Maximum", &self.max)?,
                default: number("Default", &self.default)?,
            },
            "discrete" => ParameterKind::Discrete {
                min: number("Minimum", &self.min)?,
                max: number("Maximum", &self.max)?,
                default: number("Default", &self.default)?,
            },
            "labeled" => {
                let labels = labels_of(&self.labels)?;
                let default = labels
                    .iter()
                    .position(|label| *label == self.default)
                    .ok_or_else(|| {
                        format!("Default '{}' is not one of the labels.", self.default)
                    })?;
                ParameterKind::Labeled {
                    labels,
                    default: default as u32,
                }
            }
            other => {
                return Err(format!(
                    "'{other}' is not a kind: use continuous, discrete or labeled."
                ));
            }
        };
        let mut flags = match self.scope.trim() {
            "instance" => ParameterFlags::empty(),
            "global" => ParameterFlags::GLOBAL,
            "owner" => ParameterFlags::OWNER,
            other => {
                return Err(format!(
                    "'{other}' is not a scope: use instance, global or owner."
                ));
            }
        };
        for token in self.flags.split_whitespace() {
            let (_, flag) = FLAG_NAMES
                .iter()
                .find(|(name, _)| *name == token)
                .ok_or_else(|| {
                    format!("'{token}' is not a flag: use read_only, velocity or hold_on_stop.")
                })?;
            flags |= *flag;
        }
        let definition = ParameterDefinition {
            name: self.name.clone(),
            kind,
            flags,
        };
        definition.validate().map_err(|error| error.to_string())?;
        Ok(definition)
    }
}

pub(super) fn number<T: std::str::FromStr>(field: &str, text: &str) -> Result<T, String> {
    text.trim()
        .parse()
        .map_err(|_| format!("{field} '{}' is not a usable number.", text.trim()))
}

/// The labels typed one per line. A label is its line as written, and a game
/// asks for it by name, so none may be blank or stand twice.
fn labels_of(text: &str) -> Result<Vec<String>, String> {
    let mut labels: Vec<String> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            return Err(format!("Label line {} is blank.", index + 1));
        }
        if labels.iter().any(|label| label == line) {
            return Err(format!("Label '{line}' stands twice."));
        }
        labels.push(line.to_string());
    }
    Ok(labels)
}

pub(super) fn scope_name(flags: ParameterFlags) -> &'static str {
    if flags.contains(ParameterFlags::GLOBAL) {
        "global"
    } else if flags.contains(ParameterFlags::OWNER) {
        "owner"
    } else {
        "instance"
    }
}

fn flag_names(flags: ParameterFlags) -> Vec<&'static str> {
    FLAG_NAMES
        .iter()
        .filter(|(_, flag)| flags.contains(*flag))
        .map(|(name, _)| *name)
        .collect()
}

/// One line of the panel's list.
pub(super) fn parameter_line(definition: &ParameterDefinition) -> String {
    let kind = match &definition.kind {
        ParameterKind::Continuous { min, max, default } => {
            format!("continuous {min} to {max}, default {default}")
        }
        ParameterKind::Discrete { min, max, default } => {
            format!("discrete {min} to {max}, default {default}")
        }
        ParameterKind::Labeled { labels, default } => format!(
            "labeled {}, default {}",
            labels.join(" | "),
            labels.get(*default as usize).map_or("", String::as_str)
        ),
    };
    let mut line = format!(
        "{}: {kind}, {}",
        definition.name,
        scope_name(definition.flags)
    );
    for flag in flag_names(definition.flags) {
        line.push_str(", ");
        line.push_str(flag);
    }
    line
}

struct ParameterPanel {
    form: ParameterForm,
}

impl ParameterPanel {
    fn show_form(&self, host: &mut PanelHost<'_>) -> Result<(), String> {
        host.set_text(NAME, &self.form.name)?;
        host.set_text(KIND, &self.form.kind)?;
        host.set_text(MIN, &self.form.min)?;
        host.set_text(MAX, &self.form.max)?;
        host.set_text(DEFAULT, &self.form.default)?;
        host.set_text(LABELS, &self.form.labels)?;
        host.set_text(SCOPE, &self.form.scope)?;
        host.set_text(FLAGS, &self.form.flags)
    }

    fn field(&mut self, host: &mut PanelHost<'_>, id: &str, text: String) -> Result<(), String> {
        match id {
            NAME => {
                let event: AudioEventDefinition = host.document.read()?;
                match event.parameters.iter().find(|known| known.name == text) {
                    Some(known) => {
                        self.form = ParameterForm::of(known);
                        self.show_form(host)?;
                    }
                    None => self.form.name = text,
                }
            }
            KIND => self.form.kind = text,
            MIN => self.form.min = text,
            MAX => self.form.max = text,
            DEFAULT => self.form.default = text,
            LABELS => self.form.labels = text,
            SCOPE => self.form.scope = text,
            FLAGS => self.form.flags = text,
            _ => {}
        }
        Ok(())
    }

    fn set(&self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let definition = self.form.definition()?;
        write_event(host.document, "Set Parameter", |event| {
            match event
                .parameters
                .iter_mut()
                .find(|known| known.name == definition.name)
            {
                Some(known) => {
                    match &mut event.instrument {
                        Instrument::Switch(switch) if switch.parameter == known.name => {
                            relabel_cases(switch, &known.kind, &definition.kind);
                        }
                        Instrument::MusicSwitch(switch) if switch.parameter == known.name => {
                            relabel_cases(switch, &known.kind, &definition.kind);
                        }
                        _ => {}
                    }
                    *known = definition;
                }
                None => event.parameters.push(definition),
            }
            Ok(())
        })?;
        show_list(host)
    }

    fn remove(&self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let name = &self.form.name;
        write_event(host.document, "Remove Parameter", |event| {
            let before = event.parameters.len();
            event.parameters.retain(|known| known.name != *name);
            if event.parameters.len() == before {
                return Err(format!("This event has no parameter '{name}'."));
            }
            Ok(())
        })?;
        show_list(host)
    }
}

fn show_list(host: &mut PanelHost<'_>) -> Result<(), String> {
    let event: AudioEventDefinition = host.document.read()?;
    let lines: Vec<String> = event.parameters.iter().map(parameter_line).collect();
    host.set_text(LIST, &lines.join("\n"))
}

impl AudioPanel for ParameterPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        self.form = event
            .parameters
            .iter()
            .find(|known| known.name == self.form.name)
            .or(event.parameters.first())
            .map_or_else(ParameterForm::fresh, ParameterForm::of);
        self.show_form(host)?;
        let builtins: Vec<&str> = BuiltinParameter::ALL
            .into_iter()
            .map(BuiltinParameter::name)
            .collect();
        host.set_text(BUILTINS, &format!("Built-in: {}", builtins.join(", ")))?;
        show_list(host)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        if let Some(text) = action_text(&action)? {
            return self.field(host, id, text);
        }
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        host.document.clear_diagnostics();
        match id {
            SET => self.set(host),
            REMOVE => self.remove(host),
            _ => Ok(()),
        }
    }
}
