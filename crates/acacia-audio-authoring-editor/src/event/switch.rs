//! The switch container's panel: which event each label of a parameter plays.

use acacia_audio::{AudioEventDefinition, Fade, Instrument, ParameterKind};
use acacia_audio_event_model::{
    child_options::ChildOptions, music_switch::MusicRuleMatch, music_switch::MusicSwitchContainer,
    switch::SwitchCase, switch::SwitchContainer,
};
use acacia_editor_rs::UiAction;
use acacia_editor_rs::ui::{UiEventId, UiEventPhase};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{AudioPanel, Diagnostic, PanelHost, action_text};

use super::fields::{edit_event, error, fade_text, parse_fade, show_part};
use super::instrument_edit::instrument_kind;
use super::variants::{inherits_text, overrides_text, parse_overrides};
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;

pub(super) const PARAMETER: &str = "switch-parameter";
pub(super) const CASES: &str = "switch-cases";
pub(super) const DEFAULT: &str = "switch-default";
pub(super) const CROSSFADE: &str = "switch-crossfade";
pub(super) const CHILD_PARAMETERS: &str = "switch-child-parameters";
pub(super) const CHILD_INHERIT_PARAMETERS: &str = "switch-child-inherit-parameters";
pub(super) const CHILD_INHERIT_BUS: &str = "switch-child-inherit-bus";
const RENAME_FROM: &str = "switch-rename-from";
const RENAME_TO: &str = "switch-rename-to";
const RENAME: &str = "switch-rename";
const NOTE: &str = "switch-note";
const FIELDS: &str = "switch-part-fields";
const UNCASED: &str = "switch-uncased";
const INHERITS: &str = "switch-child-inherits";

acacia_editor_rs::package_asset!("event/switch.html");

audio_panel! {
    id: "acacia-audio.event.switch",
    title: "Switch",
    data_type: EVENT_DATA_TYPE,
    document: "package://acacia-audio/event/switch.html",
    landmark: PARAMETER,
    order: 20,
    actions: &[
        PARAMETER, CASES, DEFAULT, CROSSFADE, CHILD_PARAMETERS, CHILD_INHERIT_PARAMETERS,
        CHILD_INHERIT_BUS, RENAME_FROM, RENAME_TO, RENAME,
    ],
    make: || Box::new(SwitchPanel::default()),
}

/// An empty switch on the first of the event's labeled parameters.
pub(super) fn new_switch(event: &AudioEventDefinition) -> Instrument {
    let parameter = event
        .parameters
        .iter()
        .find(|parameter| matches!(parameter.kind, ParameterKind::Labeled { .. }))
        .map(|parameter| parameter.name.clone())
        .unwrap_or_default();
    Instrument::Switch(SwitchContainer {
        parameter,
        cases: Vec::new(),
        default_event: None,
        crossfade: Fade::NONE,
        child: ChildOptions::default(),
    })
}

/// `<label> = <event>` rows. A label is as its parameter writes it, commas and
/// all, and no reference holds an equals sign, so the last one divides a row.
pub(crate) fn parse_cases(text: &str) -> Result<Vec<SwitchCase>, Diagnostic> {
    text.lines()
        .filter(|row| !row.trim().is_empty())
        .map(|row| {
            let (label, event) = row
                .rsplit_once('=')
                .ok_or_else(|| error("cases", format!("'{row}' is not <label> = <event>.")))?;
            Ok(SwitchCase {
                label: label.trim_end().to_owned(),
                event: event.trim().to_owned(),
            })
        })
        .collect()
}

pub(crate) fn cases_text(cases: &[SwitchCase]) -> String {
    cases
        .iter()
        .map(|case| format!("{} = {}", case.label, case.event))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn labels_of<'a>(
    event: &'a AudioEventDefinition,
    parameter: &str,
) -> Option<&'a [String]> {
    event
        .parameters
        .iter()
        .find(|definition| definition.name == parameter)
        .and_then(|definition| match &definition.kind {
            ParameterKind::Labeled { labels, .. } => Some(labels.as_slice()),
            _ => None,
        })
}

/// What the switch's parameter can say that no case answers.
pub(super) fn uncased_labels(event: &AudioEventDefinition) -> Vec<String> {
    let Instrument::Switch(switch) = &event.instrument else {
        return Vec::new();
    };
    labels_of(event, &switch.parameter)
        .unwrap_or_default()
        .iter()
        .filter(|label| !switch.cases.iter().any(|case| case.label == **label))
        .cloned()
        .collect()
}

/// What in a switch names a label of its parameter, each to follow that label.
pub trait SwitchLabels {
    fn label_names(&mut self) -> Vec<&mut String>;
}

impl SwitchLabels for SwitchContainer {
    fn label_names(&mut self) -> Vec<&mut String> {
        self.cases.iter_mut().map(|case| &mut case.label).collect()
    }
}

impl SwitchLabels for MusicSwitchContainer {
    fn label_names(&mut self) -> Vec<&mut String> {
        let sides = self
            .rules
            .iter_mut()
            .flat_map(|rule| [&mut rule.from, &mut rule.to])
            .filter_map(|side| match side {
                MusicRuleMatch::Case { label } => Some(label),
                MusicRuleMatch::Any => None,
            });
        self.cases
            .iter_mut()
            .map(|case| &mut case.label)
            .chain(sides)
            .collect()
    }
}

/// Carry the cases of a switch, and a music switch's rules, over a new spelling
/// of its parameter's labels, where the label at each index takes the name now
/// at that index. A list of another length says which labels went and not what
/// they became, so it moves nothing, and the uncased report and the runtime name
/// what is left over.
pub fn relabel_cases<S: SwitchLabels>(switch: &mut S, old: &ParameterKind, new: &ParameterKind) {
    let (ParameterKind::Labeled { labels: old, .. }, ParameterKind::Labeled { labels: new, .. }) =
        (old, new)
    else {
        return;
    };
    if old.len() != new.len() {
        return;
    }
    for name in switch.label_names() {
        if let Some(index) = old.iter().position(|label| *label == *name) {
            new[index].clone_into(name);
        }
    }
}

/// Rename a label of the switch's parameter and all that answers it, which the
/// runtime would refuse to find apart: every case, and every rule of a music
/// switch. Indices stay, so what sets the parameter by value, and its default,
/// still mean the same label.
pub fn rename_label(
    event: &mut AudioEventDefinition,
    old: &str,
    new: &str,
) -> Result<(), Diagnostic> {
    let name = match &event.instrument {
        Instrument::Switch(switch) => &switch.parameter,
        Instrument::MusicSwitch(switch) => &switch.parameter,
        _ => return Err(not_a_switch()),
    };
    let parameter = event
        .parameters
        .iter_mut()
        .find(|definition| definition.name == *name);
    let Some(ParameterKind::Labeled { labels, .. }) = parameter.map(|found| &mut found.kind) else {
        return Err(error(
            "parameter",
            format!("'{name}' is no labeled parameter of this event."),
        ));
    };
    if new.is_empty() {
        return Err(error("labels", "A label has a name."));
    }
    if labels.iter().any(|label| label == new) {
        return Err(error("labels", format!("'{new}' is a label already.")));
    }
    let Some(label) = labels.iter_mut().find(|label| label.as_str() == old) else {
        return Err(error("labels", format!("'{old}' is not a label.")));
    };
    new.clone_into(label);
    let names = match &mut event.instrument {
        Instrument::Switch(switch) => switch.label_names(),
        Instrument::MusicSwitch(switch) => switch.label_names(),
        _ => Vec::new(),
    };
    for name in names.into_iter().filter(|name| name.as_str() == old) {
        new.clone_into(name);
    }
    Ok(())
}

fn not_a_switch() -> Diagnostic {
    error("instrument", "This event's instrument is not a switch.")
}

/// The text of a field.
pub(super) fn apply_text(
    event: &mut AudioEventDefinition,
    id: &str,
    text: &str,
) -> Result<(), Diagnostic> {
    let Instrument::Switch(switch) = &mut event.instrument else {
        return Err(not_a_switch());
    };
    match id {
        PARAMETER => text.trim().clone_into(&mut switch.parameter),
        CASES => switch.cases = parse_cases(text)?,
        DEFAULT => {
            switch.default_event = Some(text.trim())
                .filter(|reference| !reference.is_empty())
                .map(str::to_owned);
        }
        CROSSFADE => switch.crossfade = parse_fade("crossfade", text)?,
        CHILD_PARAMETERS => {
            switch.child.parameters = parse_overrides("child.parameters", text)?;
        }
        _ => {}
    }
    Ok(())
}

/// The press of a button.
pub(super) fn apply_click(event: &mut AudioEventDefinition, id: &str) -> Result<(), Diagnostic> {
    let Instrument::Switch(switch) = &mut event.instrument else {
        return Err(not_a_switch());
    };
    match id {
        CHILD_INHERIT_PARAMETERS => {
            switch.child.inherit_parameters = !switch.child.inherit_parameters;
        }
        CHILD_INHERIT_BUS => switch.child.inherit_bus = !switch.child.inherit_bus,
        _ => {}
    }
    Ok(())
}

/// What a label with no case plays.
fn uncased_text(event: &AudioEventDefinition, switch: &SwitchContainer) -> String {
    let uncased = uncased_labels(event);
    if uncased.is_empty() {
        return String::new();
    }
    let plays = match &switch.default_event {
        Some(_) => "the default plays",
        None => "nothing plays",
    };
    format!("No case for {}: {plays}.", uncased.join("; "))
}

fn show(host: &PanelHost<'_>, event: &AudioEventDefinition) -> Result<(), String> {
    let Instrument::Switch(switch) = &event.instrument else {
        show_part(host, FIELDS, false)?;
        return host.set_text(
            NOTE,
            &format!(
                "This event plays a {} instrument; the Instrument panel makes it a switch.",
                instrument_kind(&event.instrument)
            ),
        );
    };
    host.set_text(NOTE, "")?;
    show_part(host, FIELDS, true)?;
    host.set_text(PARAMETER, &switch.parameter)?;
    host.set_text(CASES, &cases_text(&switch.cases))?;
    host.set_text(DEFAULT, switch.default_event.as_deref().unwrap_or_default())?;
    host.set_text(CROSSFADE, &fade_text(switch.crossfade))?;
    host.set_text(CHILD_PARAMETERS, &overrides_text(&switch.child.parameters))?;
    host.set_text(
        INHERITS,
        inherits_text(switch.child.inherit_parameters, switch.child.inherit_bus),
    )?;
    host.set_text(UNCASED, &uncased_text(event, switch))
}

#[derive(Default)]
struct SwitchPanel {
    rename_from: String,
    rename_to: String,
}

impl AudioPanel for SwitchPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String> {
        let event: AudioEventDefinition = host.document.read()?;
        show(host, &event)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String> {
        let id = action.authored_id()?;
        let text = action_text(&action)?;
        let clicked = action.event.what() == (UiEventId::Click, UiEventPhase::End);
        match (id, &text) {
            (RENAME_FROM, Some(text)) => text.clone_into(&mut self.rename_from),
            (RENAME_TO, Some(text)) => text.clone_into(&mut self.rename_to),
            (RENAME, None) if clicked => {
                let (from, to) = (self.rename_from.clone(), self.rename_to.clone());
                let renamed = edit_event(host, |event| rename_label(event, &from, &to))?;
                if let Some(event) = renamed {
                    self.rename_from.clear();
                    self.rename_to.clear();
                    host.set_text(RENAME_FROM, "")?;
                    host.set_text(RENAME_TO, "")?;
                    show(host, &event)?;
                }
            }
            (_, Some(text)) => {
                let edited = edit_event(host, |event| apply_text(event, id, text))?;
                if let Some(event) = edited
                    && let Instrument::Switch(switch) = &event.instrument
                {
                    host.set_text(UNCASED, &uncased_text(&event, switch))?;
                }
            }
            (_, None) if clicked => {
                if let Some(event) = edit_event(host, |event| apply_click(event, id))? {
                    show(host, &event)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}
