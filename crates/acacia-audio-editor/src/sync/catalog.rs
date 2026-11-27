//! The game syncs of a whole project: what its documents declare and use, what is
//! wrong with that, and what the manager refuses to do to it.

use std::collections::{BTreeMap, BTreeSet};

use acacia_audio::{
    AudioEventDefinition, BuiltinParameter, Instrument, ParameterDefinition, ParameterFlags,
    ParameterKind,
};
use acacia_audio_event_model::dialogue::DIALOGUE_WILDCARD;

use super::modulator_form::named;
use super::names::{
    SyncTarget, visit_binding_parameters, visit_labels, visit_parameters, visit_triggers,
};
use super::parameters::scope_name;
use acacia_audio_session_editor::catalog::ProjectDocuments;
use acacia_audio_session_editor::document::MIXER_SETTINGS_PATH;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SyncKind {
    State,
    Switch,
    Rtpc,
    Trigger,
}

pub(super) const SYNC_KINDS: [(&str, SyncKind); 4] = [
    ("state", SyncKind::State),
    ("switch", SyncKind::Switch),
    ("rtpc", SyncKind::Rtpc),
    ("trigger", SyncKind::Trigger),
];

/// The flags that say who shares a parameter. No flag means each instance holds its own.
const SCOPES: [(&str, ParameterFlags); 3] = [
    ("instance", ParameterFlags::empty()),
    ("global", ParameterFlags::GLOBAL),
    ("owner", ParameterFlags::OWNER),
];

const SCOPE_FLAGS: ParameterFlags = ParameterFlags::GLOBAL.union(ParameterFlags::OWNER);

/// A site in a document that holds a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SyncUse {
    pub(super) path: String,
    pub(super) site: String,
}

/// One game sync, under one name across the project.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SyncEntry {
    pub(super) kind: SyncKind,
    pub(super) name: String,
    /// Who shares a parameter: its scope, `mixed`, `built-in` or `undeclared`. Nothing
    /// for a state group or a trigger, which have no scope.
    pub(super) scope: &'static str,
    /// A state group's states or a switch's labels.
    pub(super) values: Vec<String>,
    pub(super) uses: Vec<SyncUse>,
}

/// Every game sync in `documents`, by kind and then by name.
pub(super) fn index(documents: &ProjectDocuments) -> Vec<SyncEntry> {
    let mut entries = parameter_entries(documents);
    entries.extend(trigger_entries(documents));
    entries.extend(state_entries(documents));
    entries.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    entries
}

fn parameter_entries(documents: &ProjectDocuments) -> Vec<SyncEntry> {
    let mut uses: BTreeMap<String, Vec<SyncUse>> = BuiltinParameter::ALL
        .into_iter()
        .map(|builtin| (builtin.name().to_string(), Vec::new()))
        .collect();
    for (path, event) in &documents.events {
        visit_parameters(&mut event.clone(), &mut |site, name| {
            uses.entry(name.clone()).or_default().push(SyncUse {
                path: path.clone(),
                site,
            });
        });
    }
    visit_binding_parameters(
        &mut documents.mixer.bus_bindings.clone(),
        &mut |site, name| {
            uses.entry(name.clone()).or_default().push(SyncUse {
                path: MIXER_SETTINGS_PATH.to_string(),
                site,
            });
        },
    );
    uses.into_iter()
        .map(|(name, uses)| {
            let switch = documents
                .events
                .iter()
                .any(|(_, event)| selects_by_label(event, &name));
            SyncEntry {
                kind: if switch {
                    SyncKind::Switch
                } else {
                    SyncKind::Rtpc
                },
                scope: scope_of(documents, &name),
                values: if switch {
                    label_values(documents, &name)
                } else {
                    Vec::new()
                },
                name,
                uses,
            }
        })
        .collect()
}

fn selects_by_label(event: &AudioEventDefinition, name: &str) -> bool {
    let labeled = event.parameters.iter().any(|definition| {
        definition.name == name && matches!(definition.kind, ParameterKind::Labeled { .. })
    });
    labeled
        || match &event.instrument {
            Instrument::Switch(switch) => switch.parameter == name,
            Instrument::MusicSwitch(music) => music.parameter == name,
            Instrument::Dialogue(dialogue) => dialogue.arguments.iter().any(|held| held == name),
            _ => false,
        }
}

fn label_values(documents: &ProjectDocuments, parameter: &str) -> Vec<String> {
    let mut values = BTreeSet::new();
    for (_, event) in &documents.events {
        visit_labels(&mut event.clone(), parameter, &mut |_, label| {
            values.insert(label.clone());
        });
    }
    values.into_iter().collect()
}

fn declarations<'a>(
    documents: &'a ProjectDocuments,
    name: &'a str,
) -> impl Iterator<Item = (&'a str, &'a ParameterDefinition)> {
    let events = documents
        .events
        .iter()
        .flat_map(|(path, event)| event.parameters.iter().map(move |one| (path.as_str(), one)));
    let mixer = documents
        .mixer
        .bus_bindings
        .parameters
        .iter()
        .map(|one| (MIXER_SETTINGS_PATH, one));
    events
        .chain(mixer)
        .filter(move |(_, definition)| definition.name == name)
}

fn scope_of(documents: &ProjectDocuments, name: &str) -> &'static str {
    if BuiltinParameter::from_name(name).is_ok() {
        return "built-in";
    }
    let scopes: BTreeSet<&'static str> = declarations(documents, name)
        .map(|(_, definition)| scope_name(definition.flags))
        .collect();
    match (scopes.len(), scopes.first()) {
        (1, Some(scope)) => scope,
        (0, _) => "undeclared",
        _ => "mixed",
    }
}

fn trigger_entries(documents: &ProjectDocuments) -> Vec<SyncEntry> {
    let mut uses: BTreeMap<String, Vec<SyncUse>> = BTreeMap::new();
    for (path, event) in &documents.events {
        visit_triggers(&mut event.clone(), &mut |site, name| {
            uses.entry(name.clone()).or_default().push(SyncUse {
                path: path.clone(),
                site,
            });
        });
    }
    uses.into_iter()
        .map(|(name, uses)| SyncEntry {
            kind: SyncKind::Trigger,
            name,
            scope: "",
            values: Vec::new(),
            uses,
        })
        .collect()
}

fn state_entries(documents: &ProjectDocuments) -> Vec<SyncEntry> {
    let mut entries: BTreeMap<&str, SyncEntry> = BTreeMap::new();
    for (path, group) in &documents.state_groups {
        let entry = entries.entry(&group.name).or_insert_with(|| SyncEntry {
            kind: SyncKind::State,
            name: group.name.clone(),
            scope: "",
            values: Vec::new(),
            uses: Vec::new(),
        });
        entry.uses.push(SyncUse {
            path: path.clone(),
            site: "name".to_string(),
        });
        for state in &group.states {
            if !entry.values.contains(&state.name) {
                entry.values.push(state.name.clone());
            }
        }
    }
    entries.into_values().collect()
}

/// Each site in `documents` that holds the name of `target`.
pub(super) fn uses_of(documents: &ProjectDocuments, target: &SyncTarget) -> Vec<SyncUse> {
    let mut uses = Vec::new();
    for (path, event) in &documents.events {
        target.visit_event(&mut event.clone(), &mut |site, _| {
            uses.push(SyncUse {
                path: path.clone(),
                site,
            });
        });
    }
    for (path, group) in &documents.state_groups {
        target.visit_group(&mut group.clone(), &mut |site, _| {
            uses.push(SyncUse {
                path: path.clone(),
                site,
            });
        });
    }
    target.visit_mixer(&mut documents.mixer.bus_bindings.clone(), &mut |site, _| {
        uses.push(SyncUse {
            path: MIXER_SETTINGS_PATH.to_string(),
            site,
        });
    });
    uses
}

/// Whether a search matches the entry: by its name, a value, or where it is used.
pub(super) fn matches_search(entry: &SyncEntry, search: &str) -> bool {
    let search = search.trim().to_lowercase();
    let holds = |text: &str| text.to_lowercase().contains(&search);
    search.is_empty()
        || holds(&entry.name)
        || entry.values.iter().any(|value| holds(value))
        || entry
            .uses
            .iter()
            .any(|used| holds(&used.path) || holds(&used.site))
}

/// What is wrong across the project, one line each.
pub(super) fn project_problems(documents: &ProjectDocuments) -> Vec<String> {
    let mut problems = Vec::new();
    let declared: BTreeSet<&str> = documents
        .events
        .iter()
        .flat_map(|(_, event)| event.parameters.iter())
        .chain(&documents.mixer.bus_bindings.parameters)
        .map(|one| one.name.as_str())
        .collect();
    for name in declared {
        problems.extend(shared_conflict(documents, name).map(|(first, second)| {
            format!(
                "{first} and {second} declare '{name}' differently while sharing it, so the \
                 engine refuses the second: conflicting global parameter definitions."
            )
        }));
        if scope_of(documents, name) == "mixed" {
            let scopes: Vec<String> = declarations(documents, name)
                .map(|(path, definition)| format!("{} in {path}", scope_name(definition.flags)))
                .collect();
            problems.push(format!(
                "'{name}' has more than one scope: {}.",
                scopes.join(", ")
            ));
        }
    }
    for (index, (path, group)) in documents.state_groups.iter().enumerate() {
        let earlier = documents.state_groups[..index]
            .iter()
            .find(|(_, other)| other.name == group.name);
        if let Some((first, _)) = earlier {
            problems.push(format!(
                "{first} and {path} both define state group '{}': the one registered last \
                 replaces the other.",
                group.name
            ));
        }
    }
    problems.extend(documents.unreadable.iter().cloned());
    problems
}

/// Two documents whose shared declarations of `name` the runtime would refuse.
fn shared_conflict<'a>(
    documents: &'a ProjectDocuments,
    name: &'a str,
) -> Option<(&'a str, &'a str)> {
    let mut shared = declarations(documents, name)
        .filter(|(_, definition)| definition.flags.intersects(SCOPE_FLAGS));
    let (first, definition) = shared.next()?;
    shared
        .find(|(_, other)| *other != definition)
        .map(|(second, _)| (first, second))
}

/// The one thing the manager's fields point at. A blank `value` means the sync itself.
pub(super) fn resolve(
    entries: &[SyncEntry],
    kind: Option<SyncKind>,
    name: &str,
    value: &str,
) -> Result<SyncTarget, String> {
    let mut found = entries
        .iter()
        .filter(|entry| entry.name == name && kind.is_none_or(|kind| entry.kind == kind));
    let Some(entry) = found.next() else {
        return Err(format!("No game sync is named '{name}'."));
    };
    if found.next().is_some() {
        return Err(format!(
            "'{name}' names more than one kind of game sync: choose a kind."
        ));
    }
    if !value.is_empty() && !entry.values.iter().any(|held| held == value) {
        return Err(format!("'{name}' has no value named '{value}'."));
    }
    Ok(match entry.kind {
        SyncKind::Rtpc => SyncTarget::Parameter(name.to_string()),
        SyncKind::Trigger => SyncTarget::Trigger(name.to_string()),
        SyncKind::Switch if value.is_empty() => SyncTarget::Parameter(name.to_string()),
        SyncKind::Switch => SyncTarget::Label {
            parameter: name.to_string(),
            label: value.to_string(),
        },
        SyncKind::State if value.is_empty() => SyncTarget::StateGroup(name.to_string()),
        SyncKind::State => SyncTarget::State {
            group: name.to_string(),
            state: value.to_string(),
        },
    })
}

/// Why `target` cannot become `name`, if so: a rename may not merge two names, and
/// may not leave a reference it could not see.
pub(super) fn check_rename(
    documents: &ProjectDocuments,
    entries: &[SyncEntry],
    target: &SyncTarget,
    name: &str,
) -> Result<(), String> {
    if name.is_empty() {
        return Err("A new name cannot be empty.".to_string());
    }
    if name == target.name() {
        return Err(format!("It is already named '{name}'."));
    }
    readable(documents)?;
    let taken = |kinds: &[SyncKind], what: &str| {
        if entries
            .iter()
            .any(|entry| kinds.contains(&entry.kind) && entry.name == name)
        {
            return Err(format!("'{name}' already names {what}."));
        }
        Ok(())
    };
    match target {
        SyncTarget::Parameter(old) => {
            built_in(old)?;
            built_in(name)?;
            taken(&[SyncKind::Switch, SyncKind::Rtpc], "a parameter")
        }
        SyncTarget::Trigger(_) => taken(&[SyncKind::Trigger], "a trigger"),
        SyncTarget::StateGroup(_) => taken(&[SyncKind::State], "a state group"),
        SyncTarget::Label { parameter, .. } => {
            if name == DIALOGUE_WILDCARD {
                return Err(format!("'{name}' is the dialogue wildcard, not a label."));
            }
            value_free(entries, parameter, name)
        }
        SyncTarget::State { group, .. } => value_free(entries, group, name),
    }
}

fn value_free(entries: &[SyncEntry], owner: &str, name: &str) -> Result<(), String> {
    let held = entries
        .iter()
        .any(|entry| entry.name == owner && entry.values.iter().any(|value| value == name));
    if held {
        return Err(format!("'{owner}' already has a value named '{name}'."));
    }
    Ok(())
}

/// The flags of `scope`, if `target` can take it.
pub(super) fn check_scope(
    documents: &ProjectDocuments,
    target: &SyncTarget,
    scope: &str,
) -> Result<ParameterFlags, String> {
    let SyncTarget::Parameter(name) = target else {
        return Err("Only a switch or an RTPC has a scope.".to_string());
    };
    let flags = named(&SCOPES, "a scope", scope)?;
    readable(documents)?;
    built_in(name)?;
    let mut bound = documents.mixer.bus_bindings.parameters.iter();
    if flags != ParameterFlags::GLOBAL && bound.any(|one| one.name == *name) {
        return Err(format!(
            "{MIXER_SETTINGS_PATH} binds buses to '{name}', and bus state is shared by every \
             instance, so it stays global."
        ));
    }
    let mut declared = declarations(documents, name);
    let Some((first, definition)) = declared.next() else {
        return Err(format!(
            "No event declares '{name}', so it has no scope to set."
        ));
    };
    if flags.is_empty() {
        return Ok(flags);
    }
    if let Some((second, _)) = declared.find(|(_, other)| unscoped(other) != unscoped(definition)) {
        return Err(format!(
            "{first} and {second} declare '{name}' differently, and the engine refuses that \
             for a shared parameter. Make them the same first."
        ));
    }
    Ok(flags)
}

/// Give every declaration of `name` in `event` the scope `flags`.
pub(super) fn set_scope(event: &mut AudioEventDefinition, name: &str, flags: ParameterFlags) {
    for definition in &mut event.parameters {
        if definition.name == name {
            definition.flags.remove(SCOPE_FLAGS);
            definition.flags.insert(flags);
        }
    }
}

fn unscoped(definition: &ParameterDefinition) -> ParameterDefinition {
    let mut definition = definition.clone();
    definition.flags.remove(SCOPE_FLAGS);
    definition
}

fn readable(documents: &ProjectDocuments) -> Result<(), String> {
    match documents.unreadable.first() {
        Some(line) => Err(format!(
            "A document cannot be read, so what it references would be missed: {line}"
        )),
        None => Ok(()),
    }
}

fn built_in(name: &str) -> Result<(), String> {
    if BuiltinParameter::from_name(name).is_ok() {
        return Err(format!("'{name}' is a built-in parameter."));
    }
    Ok(())
}
