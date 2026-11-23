//! Where the project's documents hold the names of its game syncs. There is one walk
//! per kind of name, over mutable documents, so what a search finds and what a
//! rename changes cannot differ.

use std::collections::BTreeMap;

use acacia_audio::{
    AudioBusBindings, AudioEventDefinition, AudioStateGroup, EventCommand, EventLayer, Instrument,
    ParameterKind,
};
use acacia_audio_device::{
    event::dialogue::DIALOGUE_WILDCARD, event::music_switch::MusicRuleMatch,
    event::stinger::StingerTable, event::switch::SwitchCase,
};

use crate::document::FieldEdit;

/// Called with a site's field path and the name it holds.
pub(super) type Visit<'a> = dyn FnMut(String, &mut String) + 'a;

const CHILD: &str = "instrument.child.parameters";

/// Every parameter name an event holds. The match is exhaustive so a new instrument
/// has to say what it names.
pub(super) fn visit_parameters(event: &mut AudioEventDefinition, visit: &mut Visit<'_>) {
    for (index, parameter) in event.parameters.iter_mut().enumerate() {
        visit(format!("parameters[{index}].name"), &mut parameter.name);
    }
    for (index, automation) in event.automation.iter_mut().enumerate() {
        visit(
            format!("automation[{index}].parameter"),
            &mut automation.parameter,
        );
    }
    for (index, action) in event.timeline.actions.iter_mut().enumerate() {
        let field = format!("timeline.actions[{index}].command");
        visit_command(&field, &mut action.command, visit);
    }
    for (index, transition) in event.timeline.transitions.iter_mut().enumerate() {
        let field = format!("timeline.transitions[{index}]");
        for (at, condition) in transition.conditions.iter_mut().enumerate() {
            visit(
                format!("{field}.conditions[{at}].parameter"),
                &mut condition.parameter,
            );
        }
        if let Some(layer) = &mut transition.instrument {
            visit_layer(&format!("{field}.instrument"), layer, visit);
        }
    }
    match &mut event.instrument {
        Instrument::Command { command } => visit_command("instrument.command", command, visit),
        Instrument::Nested { parameters, .. } => {
            visit_overrides("instrument.parameters", parameters, visit);
        }
        Instrument::Layered { layers } => {
            for (index, layer) in layers.iter_mut().enumerate() {
                visit_layer(&format!("instrument.layers[{index}]"), layer, visit);
            }
        }
        Instrument::Switch(switch) => {
            visit("instrument.parameter".to_string(), &mut switch.parameter);
            visit_overrides(CHILD, &mut switch.child.parameters, visit);
        }
        Instrument::MusicSwitch(music) => {
            visit("instrument.parameter".to_string(), &mut music.parameter);
            visit_overrides(CHILD, &mut music.child.parameters, visit);
        }
        Instrument::Playlist(playlist) => {
            visit_overrides(CHILD, &mut playlist.child.parameters, visit);
        }
        Instrument::Dialogue(dialogue) => {
            for (index, argument) in dialogue.arguments.iter_mut().enumerate() {
                visit(format!("instrument.arguments[{index}]"), argument);
            }
            visit_overrides(CHILD, &mut dialogue.child.parameters, visit);
        }
        Instrument::Snapshot { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Programmer { .. } => {}
    }
}

/// Every parameter name the mixer's bus bindings hold. Each site is the path a
/// settings edit takes.
pub(super) fn visit_binding_parameters(table: &mut AudioBusBindings, visit: &mut Visit<'_>) {
    for (index, parameter) in table.parameters.iter_mut().enumerate() {
        visit(
            format!("bus_bindings.parameters[{index}].name"),
            &mut parameter.name,
        );
    }
    for (index, binding) in table.bindings.iter_mut().enumerate() {
        visit(
            format!("bus_bindings.bindings[{index}].parameter"),
            &mut binding.parameter,
        );
    }
    for (index, meter) in table.meters.iter_mut().enumerate() {
        visit(
            format!("bus_bindings.meters[{index}].parameter"),
            &mut meter.parameter,
        );
    }
}

fn visit_layer(field: &str, layer: &mut EventLayer, visit: &mut Visit<'_>) {
    if let Some(crossfade) = &mut layer.crossfade {
        visit(
            format!("{field}.crossfade.parameter"),
            &mut crossfade.parameter,
        );
    }
}

fn visit_command(field: &str, command: &mut EventCommand, visit: &mut Visit<'_>) {
    match command {
        EventCommand::StartEvent { parameters, .. } => {
            visit_overrides(&format!("{field}.parameters"), parameters, visit);
        }
        EventCommand::SetParameter { parameter, .. }
        | EventCommand::SetGlobalParameter { parameter, .. } => {
            visit(format!("{field}.parameter"), parameter);
        }
        EventCommand::StopEvent { .. } => {}
    }
}

/// A map's names are its keys, so each comes out and goes back under what it became.
fn visit_overrides(field: &str, overrides: &mut BTreeMap<String, f32>, visit: &mut Visit<'_>) {
    for (mut name, value) in std::mem::take(overrides) {
        visit(format!("{field}.{name}"), &mut name);
        overrides.insert(name, value);
    }
}

/// Every label an event holds for `parameter`. A dialogue's wildcard is not a label.
pub(super) fn visit_labels(
    event: &mut AudioEventDefinition,
    parameter: &str,
    visit: &mut Visit<'_>,
) {
    for (index, definition) in event.parameters.iter_mut().enumerate() {
        let ParameterKind::Labeled { labels, .. } = &mut definition.kind else {
            continue;
        };
        if definition.name == parameter {
            for (at, label) in labels.iter_mut().enumerate() {
                visit(format!("parameters[{index}].kind.labels[{at}]"), label);
            }
        }
    }
    match &mut event.instrument {
        Instrument::Switch(switch) if switch.parameter == parameter => {
            visit_cases(&mut switch.cases, visit);
        }
        Instrument::MusicSwitch(music) if music.parameter == parameter => {
            visit_cases(&mut music.cases, visit);
            for (index, rule) in music.rules.iter_mut().enumerate() {
                for (end, matched) in [("from", &mut rule.from), ("to", &mut rule.to)] {
                    if let MusicRuleMatch::Case { label } = matched {
                        visit(format!("instrument.rules[{index}].{end}.label"), label);
                    }
                }
            }
        }
        Instrument::Dialogue(dialogue) => {
            for (position, argument) in dialogue.arguments.iter().enumerate() {
                if argument != parameter {
                    continue;
                }
                for (index, entry) in dialogue.entries.iter_mut().enumerate() {
                    let Some(label) = entry.path.get_mut(position) else {
                        continue;
                    };
                    if label != DIALOGUE_WILDCARD {
                        let site = format!("instrument.entries[{index}].path[{position}]");
                        visit(site, label);
                    }
                }
            }
        }
        _ => {}
    }
}

fn visit_cases(cases: &mut [SwitchCase], visit: &mut Visit<'_>) {
    for (index, case) in cases.iter_mut().enumerate() {
        visit(format!("instrument.cases[{index}].label"), &mut case.label);
    }
}

/// Every stinger trigger an event holds.
pub(super) fn visit_triggers(event: &mut AudioEventDefinition, visit: &mut Visit<'_>) {
    visit_table("timeline.stingers", &mut event.timeline.stingers, visit);
    match &mut event.instrument {
        Instrument::MusicSwitch(music) => {
            visit_table("instrument.stingers", &mut music.stingers, visit);
        }
        Instrument::Playlist(playlist) => {
            visit_table("instrument.stingers", &mut playlist.stingers, visit);
        }
        Instrument::Command { .. }
        | Instrument::Snapshot { .. }
        | Instrument::Nested { .. }
        | Instrument::Layered { .. }
        | Instrument::Single { .. }
        | Instrument::Multi { .. }
        | Instrument::Scatterer { .. }
        | Instrument::Programmer { .. }
        | Instrument::Switch(_)
        | Instrument::Dialogue(_) => {}
    }
}

fn visit_table(field: &str, table: &mut StingerTable, visit: &mut Visit<'_>) {
    for (index, stinger) in table.entries.iter_mut().enumerate() {
        visit(
            format!("{field}.entries[{index}].trigger"),
            &mut stinger.trigger,
        );
    }
}

/// Every state name a group holds.
pub(super) fn visit_states(group: &mut AudioStateGroup, visit: &mut Visit<'_>) {
    for (index, state) in group.states.iter_mut().enumerate() {
        visit(format!("states[{index}].name"), &mut state.name);
    }
    visit("default_state".to_string(), &mut group.default_state);
    for (index, transition) in group.transitions.iter_mut().enumerate() {
        visit(format!("transitions[{index}].from"), &mut transition.from);
        visit(format!("transitions[{index}].to"), &mut transition.to);
    }
}

/// One name the manager can find and rename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SyncTarget {
    Parameter(String),
    Label { parameter: String, label: String },
    Trigger(String),
    StateGroup(String),
    State { group: String, state: String },
}

impl SyncTarget {
    pub(super) fn name(&self) -> &str {
        match self {
            Self::Parameter(name) | Self::Trigger(name) | Self::StateGroup(name) => name,
            Self::Label { label, .. } => label,
            Self::State { state, .. } => state,
        }
    }

    /// Visit each site in `event` that holds this name.
    pub(super) fn visit_event(&self, event: &mut AudioEventDefinition, visit: &mut Visit<'_>) {
        let old = self.name();
        let mut matching = |site: String, name: &mut String| {
            if name == old {
                visit(site, name);
            }
        };
        match self {
            Self::Parameter(_) => visit_parameters(event, &mut matching),
            Self::Label { parameter, .. } => visit_labels(event, parameter, &mut matching),
            Self::Trigger(_) => visit_triggers(event, &mut matching),
            Self::StateGroup(_) | Self::State { .. } => {}
        }
    }

    /// Visit each site in `group` that holds this name.
    pub(super) fn visit_group(&self, group: &mut AudioStateGroup, visit: &mut Visit<'_>) {
        match self {
            Self::StateGroup(name) if group.name == *name => {
                visit("name".to_string(), &mut group.name);
            }
            Self::State {
                group: owner,
                state,
            } if group.name == *owner => {
                visit_states(group, &mut |site, name| {
                    if name == state {
                        visit(site, name);
                    }
                });
            }
            _ => {}
        }
    }

    /// Visit each site in the mixer that holds this name. Of the game syncs, only a
    /// parameter is named there.
    pub(super) fn visit_mixer(&self, bindings: &mut AudioBusBindings, visit: &mut Visit<'_>) {
        let Self::Parameter(old) = self else {
            return;
        };
        visit_binding_parameters(bindings, &mut |site, held| {
            if held == old {
                visit(site, held);
            }
        });
    }

    /// The settings edits that rename this in the mixer.
    pub(super) fn rename_mixer(&self, bindings: &AudioBusBindings, name: &str) -> Vec<FieldEdit> {
        let mut edits = Vec::new();
        self.visit_mixer(&mut bindings.clone(), &mut |site, _| {
            edits.push(FieldEdit::set(site, name));
        });
        edits
    }

    pub(super) fn rename_event(&self, event: &mut AudioEventDefinition, name: &str) {
        self.visit_event(event, &mut |_, held| *held = name.to_string());
    }

    pub(super) fn rename_group(&self, group: &mut AudioStateGroup, name: &str) {
        self.visit_group(group, &mut |_, held| *held = name.to_string());
    }
}
