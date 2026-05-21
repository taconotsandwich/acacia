//! TOML schema for `.acacia` node files, scoped to the state machine code generator.
//!
//! Mirrors the shape documented in the spec (`7g_state-machine.md` sections 4 and 8).
//! This module is intentionally a pure data-binding layer: no validation or processing
//! happens here -- see [`crate::state_machine_loader`] for that.

use serde::Deserialize;
use std::collections::BTreeMap;

/// Top-level structure of a `.acacia` node file.
///
/// A node file is an array of node entries declared via `[[node]]`. Each entry may
/// embed zero, one, or many state machines.
#[derive(Debug, Deserialize)]
pub struct NodeFile {
    #[serde(default, rename = "node")]
    pub nodes: Vec<NodeEntry>,
}

/// A single node entry in a `.acacia` file.
///
/// `state_machine` is the singular form for nodes with exactly one FSM. `state_machines`
/// is the plural form keyed by machine name. Both may be present, in which case both
/// generate units; only one is typical.
#[derive(Debug, Deserialize)]
pub struct NodeEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub state_machine: Option<StateMachineDef>,
    #[serde(default)]
    pub state_machines: Option<BTreeMap<String, StateMachineDef>>,
}

/// Inline definition of a single state machine.
///
/// `states` uses [`BTreeMap`] so iteration is alphabetical -- this guarantees stable
/// codegen output regardless of TOML key ordering.
#[derive(Debug, Deserialize)]
pub struct StateMachineDef {
    pub initial: String,
    #[serde(default)]
    pub states: BTreeMap<String, StateDef>,
    #[serde(default)]
    pub transitions: Vec<TransitionDef>,
}

/// A state in an FSM, with optional enter/update/exit action slot lists.
///
/// All three slots default to empty. An empty state is a valid passive node.
#[derive(Debug, Deserialize, Default)]
pub struct StateDef {
    #[serde(default)]
    pub on_enter: Vec<String>,
    #[serde(default)]
    pub on_update: Vec<String>,
    #[serde(default)]
    pub on_exit: Vec<String>,
}

/// A directed edge between two states, evaluated each tick.
///
/// `from` may be `"*"` to denote an any-state (wildcard) transition. `guard_condition`
/// is an empty string when no guard is configured.
#[derive(Debug, Deserialize)]
pub struct TransitionDef {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub delay: f32,
    pub condition: String,
    #[serde(default)]
    pub guard_condition: String,
}
