//! Discovery, parsing, and validation of state machine definitions from `.acacia` files.
//!
//! The loader walks a directory recursively, parses each `*.acacia` file into a
//! [`NodeFile`], and produces a flat list of [`StateMachineUnit`] values ready for
//! the C# emitter. Validation enforces the rules in spec section 5.2:
//!
//! - Each state machine must define at least one state.
//! - The `initial` state must be one of the defined states.
//! - Every transition's `to` must reference a defined state.
//! - Every transition's `from` must reference a defined state or be the wildcard `"*"`.
//!
//! Duplicate state names are caught implicitly by the TOML parser (duplicate inline
//! tables are a parse error).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use thiserror::Error;

use crate::node_file::{NodeEntry, NodeFile, StateDef, StateMachineDef, TransitionDef};

/// Errors produced while loading and validating state machine definitions.
#[derive(Debug, Error)]
pub enum StateMachineLoadError {
    #[error("failed to read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },

    #[error("failed to parse {path}: {source}")]
    Parse {
        path: String,
        source: toml::de::Error,
    },

    #[error("{path} node {node_id}: state machine has no states defined")]
    NoStates { path: String, node_id: String },

    #[error("{path} node {node_id}: initial state '{initial}' is not defined")]
    UndefinedInitialState {
        path: String,
        node_id: String,
        initial: String,
    },

    #[error("{path} node {node_id}: transition references undefined state '{state}'")]
    UndefinedTransitionState {
        path: String,
        node_id: String,
        state: String,
    },
}

/// A single state machine ready for code emission.
///
/// One unit corresponds to one generated `.g.cs` file. For a node with multiple named
/// machines under `state_machines`, each named machine produces a distinct unit.
#[derive(Debug, Clone)]
pub struct StateMachineUnit {
    /// Generated class name: `{NodeName}{MachineSuffix}{ClassSuffix}`.
    pub class_name: String,
    /// Source file path, relative to the input directory, with forward slashes.
    pub source_file: String,
    /// Owning node's UUID, recorded in the `.g.cs` header for traceability.
    pub node_id: String,
    /// Initial state name, validated to exist in `states`.
    pub initial: String,
    /// All states, sorted alphabetically (from the source [`BTreeMap`]).
    pub states: Vec<StateUnit>,
    /// All transitions, in declaration order from the TOML file.
    pub transitions: Vec<TransitionUnit>,
    /// All unique action method names referenced across every state slot, sorted.
    pub action_names: Vec<String>,
    /// All unique condition method names (conditions + guards), sorted.
    pub condition_names: Vec<String>,
}

/// A state's enter/update/exit action lists, preserving order within each slot.
#[derive(Debug, Clone)]
pub struct StateUnit {
    pub name: String,
    pub on_enter: Vec<String>,
    pub on_update: Vec<String>,
    pub on_exit: Vec<String>,
}

/// A transition descriptor with the guard normalized to an `Option`.
#[derive(Debug, Clone)]
pub struct TransitionUnit {
    /// Source state name, or `"*"` for any-state transitions.
    pub from: String,
    pub to: String,
    pub priority: i32,
    pub delay: f32,
    pub condition: String,
    /// `None` when the TOML `guard_condition` was empty.
    pub guard: Option<String>,
}

/// Recursively scan `input_dir` for `*.acacia` files, parse them, and build units.
///
/// Files are visited in deterministic (sorted full path) order so codegen output is
/// reproducible. Returns a flat list across all files.
pub fn load_dir(
    input_dir: &Path,
    class_suffix: &str,
) -> Result<Vec<StateMachineUnit>, StateMachineLoadError> {
    let mut files = Vec::new();
    collect_acacia_files(input_dir, &mut files)?;
    files.sort();

    let mut units = Vec::new();
    for path in &files {
        let content = std::fs::read_to_string(path).map_err(|e| StateMachineLoadError::Io {
            path: path.display().to_string(),
            source: e,
        })?;
        let rel = relative_with_slashes(input_dir, path);
        let file_units = load_str(&content, &rel, class_suffix)?;
        units.extend(file_units);
    }
    Ok(units)
}

/// Parse a single `.acacia` file's content into units (no file IO).
///
/// `file_path` is used purely for error messages and the `Source:` header in
/// generated C#; it does not need to refer to an existing file.
pub fn load_str(
    content: &str,
    file_path: &str,
    class_suffix: &str,
) -> Result<Vec<StateMachineUnit>, StateMachineLoadError> {
    let file: NodeFile = toml::from_str(content).map_err(|e| StateMachineLoadError::Parse {
        path: file_path.to_string(),
        source: e,
    })?;

    let mut units = Vec::new();
    for node in &file.nodes {
        build_units_for_node(node, file_path, class_suffix, &mut units)?;
    }
    Ok(units)
}

fn collect_acacia_files(
    dir: &Path,
    out: &mut Vec<std::path::PathBuf>,
) -> Result<(), StateMachineLoadError> {
    let entries = std::fs::read_dir(dir).map_err(|e| StateMachineLoadError::Io {
        path: dir.display().to_string(),
        source: e,
    })?;
    for entry in entries {
        let entry = entry.map_err(|e| StateMachineLoadError::Io {
            path: dir.display().to_string(),
            source: e,
        })?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|e| StateMachineLoadError::Io {
            path: path.display().to_string(),
            source: e,
        })?;
        if file_type.is_dir() {
            collect_acacia_files(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "acacia") {
            out.push(path);
        }
    }
    Ok(())
}

fn relative_with_slashes(base: &Path, full: &Path) -> String {
    let rel = full.strip_prefix(base).unwrap_or(full);
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            std::path::Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            std::path::Component::CurDir => {}
            other => parts.push(other.as_os_str().to_string_lossy().into_owned()),
        }
    }
    parts.join("/")
}

fn build_units_for_node(
    node: &NodeEntry,
    file_path: &str,
    class_suffix: &str,
    out: &mut Vec<StateMachineUnit>,
) -> Result<(), StateMachineLoadError> {
    if let Some(def) = &node.state_machine {
        let class_name = format!("{}{}", node.name, class_suffix);
        out.push(build_unit(def, &class_name, file_path, &node.id)?);
    }
    if let Some(machines) = &node.state_machines {
        for (machine_name, def) in machines {
            let class_name = format!("{}{}{}", node.name, pascalize(machine_name), class_suffix);
            out.push(build_unit(def, &class_name, file_path, &node.id)?);
        }
    }
    Ok(())
}

fn build_unit(
    def: &StateMachineDef,
    class_name: &str,
    file_path: &str,
    node_id: &str,
) -> Result<StateMachineUnit, StateMachineLoadError> {
    validate(def, file_path, node_id)?;

    let states: Vec<StateUnit> = def
        .states
        .iter()
        .map(|(name, state)| build_state_unit(name, state))
        .collect();

    let transitions: Vec<TransitionUnit> =
        def.transitions.iter().map(build_transition_unit).collect();

    let action_names = collect_action_names(&def.states);
    let condition_names = collect_condition_names(&def.transitions);

    Ok(StateMachineUnit {
        class_name: class_name.to_string(),
        source_file: file_path.to_string(),
        node_id: node_id.to_string(),
        initial: def.initial.clone(),
        states,
        transitions,
        action_names,
        condition_names,
    })
}

fn build_state_unit(name: &str, state: &StateDef) -> StateUnit {
    StateUnit {
        name: name.to_string(),
        on_enter: state.on_enter.clone(),
        on_update: state.on_update.clone(),
        on_exit: state.on_exit.clone(),
    }
}

fn build_transition_unit(t: &TransitionDef) -> TransitionUnit {
    TransitionUnit {
        from: t.from.clone(),
        to: t.to.clone(),
        priority: t.priority,
        delay: t.delay,
        condition: t.condition.clone(),
        guard: if t.guard_condition.is_empty() {
            None
        } else {
            Some(t.guard_condition.clone())
        },
    }
}

fn validate(
    def: &StateMachineDef,
    file_path: &str,
    node_id: &str,
) -> Result<(), StateMachineLoadError> {
    if def.states.is_empty() {
        return Err(StateMachineLoadError::NoStates {
            path: file_path.to_string(),
            node_id: node_id.to_string(),
        });
    }
    if !def.states.contains_key(&def.initial) {
        return Err(StateMachineLoadError::UndefinedInitialState {
            path: file_path.to_string(),
            node_id: node_id.to_string(),
            initial: def.initial.clone(),
        });
    }
    for t in &def.transitions {
        if !def.states.contains_key(&t.to) {
            return Err(StateMachineLoadError::UndefinedTransitionState {
                path: file_path.to_string(),
                node_id: node_id.to_string(),
                state: t.to.clone(),
            });
        }
        if t.from != "*" && !def.states.contains_key(&t.from) {
            return Err(StateMachineLoadError::UndefinedTransitionState {
                path: file_path.to_string(),
                node_id: node_id.to_string(),
                state: t.from.clone(),
            });
        }
    }
    Ok(())
}

fn collect_action_names(states: &BTreeMap<String, StateDef>) -> Vec<String> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    for state in states.values() {
        for name in state
            .on_enter
            .iter()
            .chain(state.on_update.iter())
            .chain(state.on_exit.iter())
        {
            set.insert(name.clone());
        }
    }
    set.into_iter().collect()
}

fn collect_condition_names(transitions: &[TransitionDef]) -> Vec<String> {
    let mut set: BTreeSet<String> = BTreeSet::new();
    for t in transitions {
        set.insert(t.condition.clone());
        if !t.guard_condition.is_empty() {
            set.insert(t.guard_condition.clone());
        }
    }
    set.into_iter().collect()
}

/// Uppercase the first character of `s`. Assumes `s` is otherwise a valid C# identifier.
fn pascalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => {
            let mut out: String = first.to_uppercase().collect();
            out.extend(chars);
            out
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_single_machine_class_name() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "Idle"

[node.state_machine.states.Idle]
"#;
        let units = load_str(toml, "test.acacia", "SM").unwrap();
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].class_name, "PlayerSM");
        assert_eq!(units[0].node_id, "abc");
    }

    #[test]
    fn multi_machine_class_names_are_pascalized() {
        let toml = r#"
[[node]]
id = "abc"
name = "PlayerCharacter"

[node.state_machines.locomotion]
initial = "Idle"
[node.state_machines.locomotion.states.Idle]

[node.state_machines.weapon]
initial = "Holstered"
[node.state_machines.weapon.states.Holstered]
"#;
        let units = load_str(toml, "test.acacia", "SM").unwrap();
        assert_eq!(units.len(), 2);
        let names: Vec<&str> = units.iter().map(|u| u.class_name.as_str()).collect();
        assert!(names.contains(&"PlayerCharacterLocomotionSM"));
        assert!(names.contains(&"PlayerCharacterWeaponSM"));
    }

    #[test]
    fn action_names_are_deduped_and_sorted() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "A"

[node.state_machine.states.A]
on_enter = ["Beta", "Alpha"]
on_exit = ["Alpha"]

[node.state_machine.states.B]
on_update = ["Gamma", "Beta"]
"#;
        let units = load_str(toml, "test.acacia", "SM").unwrap();
        assert_eq!(units[0].action_names, vec!["Alpha", "Beta", "Gamma"]);
    }

    #[test]
    fn condition_names_include_guards() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "A"

[node.state_machine.states.A]
[node.state_machine.states.B]

[[node.state_machine.transitions]]
from = "A"
to = "B"
condition = "IsReady"
guard_condition = "StillReady"

[[node.state_machine.transitions]]
from = "B"
to = "A"
condition = "IsReady"
"#;
        let units = load_str(toml, "test.acacia", "SM").unwrap();
        assert_eq!(units[0].condition_names, vec!["IsReady", "StillReady"]);
    }

    #[test]
    fn states_are_alphabetical() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "Idle"

[node.state_machine.states.Zeta]
[node.state_machine.states.Alpha]
[node.state_machine.states.Idle]
"#;
        let units = load_str(toml, "test.acacia", "SM").unwrap();
        let names: Vec<&str> = units[0].states.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["Alpha", "Idle", "Zeta"]);
    }

    #[test]
    fn transitions_preserve_declaration_order() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "A"

[node.state_machine.states.A]
[node.state_machine.states.B]

[[node.state_machine.transitions]]
from = "A"
to = "B"
condition = "First"

[[node.state_machine.transitions]]
from = "A"
to = "B"
condition = "Second"

[[node.state_machine.transitions]]
from = "B"
to = "A"
condition = "Third"
"#;
        let units = load_str(toml, "test.acacia", "SM").unwrap();
        let conds: Vec<&str> = units[0]
            .transitions
            .iter()
            .map(|t| t.condition.as_str())
            .collect();
        assert_eq!(conds, vec!["First", "Second", "Third"]);
    }

    #[test]
    fn empty_guard_condition_becomes_none() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "A"

[node.state_machine.states.A]
[node.state_machine.states.B]

[[node.state_machine.transitions]]
from = "A"
to = "B"
condition = "C"
guard_condition = ""
"#;
        let units = load_str(toml, "test.acacia", "SM").unwrap();
        assert_eq!(units[0].transitions[0].guard, None);
    }

    #[test]
    fn rejects_transition_to_undefined_state() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "Idle"

[node.state_machine.states.Idle]
[[node.state_machine.transitions]]
from = "Idle"
to = "Flying"
condition = "X"
"#;
        let err = load_str(toml, "<test>", "SM").unwrap_err();
        assert!(matches!(
            err,
            StateMachineLoadError::UndefinedTransitionState { ref state, .. } if state == "Flying"
        ));
    }

    #[test]
    fn rejects_transition_from_undefined_state() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "Idle"

[node.state_machine.states.Idle]
[[node.state_machine.transitions]]
from = "Walking"
to = "Idle"
condition = "X"
"#;
        let err = load_str(toml, "<test>", "SM").unwrap_err();
        assert!(matches!(
            err,
            StateMachineLoadError::UndefinedTransitionState { ref state, .. } if state == "Walking"
        ));
    }

    #[test]
    fn rejects_undefined_initial_state() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "Sleeping"

[node.state_machine.states.Idle]
"#;
        let err = load_str(toml, "<test>", "SM").unwrap_err();
        assert!(matches!(
            err,
            StateMachineLoadError::UndefinedInitialState { ref initial, .. } if initial == "Sleeping"
        ));
    }

    #[test]
    fn rejects_empty_states() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "Idle"
"#;
        let err = load_str(toml, "<test>", "SM").unwrap_err();
        assert!(matches!(err, StateMachineLoadError::NoStates { .. }));
    }

    #[test]
    fn accepts_any_state_wildcard() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"

[node.state_machine]
initial = "Idle"

[node.state_machine.states.Idle]
[node.state_machine.states.Dead]

[[node.state_machine.transitions]]
from = "*"
to = "Dead"
condition = "IsDead"
"#;
        let units = load_str(toml, "<test>", "SM").unwrap();
        assert_eq!(units[0].transitions[0].from, "*");
    }

    #[test]
    fn duplicate_state_keys_caught_by_toml_parser() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"
[node.state_machine]
initial = "Idle"
[node.state_machine.states.Idle]
[node.state_machine.states.Idle]
"#;
        let err = load_str(toml, "<test>", "SM").unwrap_err();
        assert!(matches!(err, StateMachineLoadError::Parse { .. }));
    }

    #[test]
    fn node_without_state_machine_produces_no_units() {
        let toml = r#"
[[node]]
id = "abc"
name = "Player"
"#;
        let units = load_str(toml, "<test>", "SM").unwrap();
        assert!(units.is_empty());
    }
}
