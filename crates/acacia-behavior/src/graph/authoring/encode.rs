//! The bytes the runtime reads: the graph format of `graph::binary`, and the
//! config format the managed `BehaviorTaskConfig` decodes.

use std::collections::BTreeMap;

use acacia_core::AssetId;

use super::super::binary::{
    BEHAVIOR_GRAPH_V2, MAGIC, RawBtNode, RawFsmRegion, RawGraph, RawRegion, RawRegionBody,
    RawSource,
};
use crate::LayerStatus;

/// A typed task's config value, by the kind the format gives it.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum ConfigValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    String(String),
    Enum(String),
    AssetRef(AssetId),
    Identifier(u32),
}

/// A typed task's config. A sorted map is the strictly ascending field order
/// the decoder requires.
pub(super) fn encode_config(fields: &BTreeMap<String, ConfigValue>) -> Vec<u8> {
    let mut out = Vec::new();
    write_u32(&mut out, fields.len() as u32);
    for (name, value) in fields {
        write_string(&mut out, name);
        match value {
            ConfigValue::Bool(value) => {
                out.push(1);
                out.push(u8::from(*value));
            }
            ConfigValue::Int(value) => {
                out.push(2);
                out.extend_from_slice(&value.to_le_bytes());
            }
            ConfigValue::Float(value) => {
                out.push(3);
                out.extend_from_slice(&value.to_le_bytes());
            }
            ConfigValue::String(value) => {
                out.push(4);
                write_string(&mut out, value);
            }
            ConfigValue::Enum(member) => {
                out.push(5);
                write_string(&mut out, member);
            }
            ConfigValue::AssetRef(asset) => {
                out.push(6);
                out.extend_from_slice(asset.uuid().as_bytes());
            }
            ConfigValue::Identifier(value) => {
                out.push(7);
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    out
}

pub(super) fn encode_graph(graph: &RawGraph) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&BEHAVIOR_GRAPH_V2.to_le_bytes());
    out.extend_from_slice(&(graph.root_completion as u16).to_le_bytes());
    write_optional_string(&mut out, graph.target_brain.as_deref());
    write_string(&mut out, &graph.root_region);
    write_u32(&mut out, graph.regions.len() as u32);
    for region in &graph.regions {
        write_region(&mut out, region);
    }
    if let Some(source) = &graph.source {
        write_source(&mut out, source);
    }
    out
}

/// The whole graph hashed with a zero revision, which is the revision it then carries.
pub(super) fn stamp_revision(graph: &mut RawGraph) -> Vec<u8> {
    let revision = fnv1a(&encode_graph(graph));
    if let Some(source) = &mut graph.source {
        source.revision = revision;
    }
    encode_graph(graph)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn write_source(out: &mut Vec<u8>, source: &RawSource) {
    let mut section = Vec::new();
    section.extend_from_slice(&source.graph.to_be_bytes());
    section.extend_from_slice(&source.revision.to_le_bytes());
    write_u32(&mut section, source.regions.len() as u32);
    for region in &source.regions {
        section.extend_from_slice(&region.region.to_be_bytes());
        write_u32(&mut section, region.members.len() as u32);
        for member in &region.members {
            section.extend_from_slice(&member.to_be_bytes());
        }
    }
    write_u32(out, section.len() as u32);
    out.extend_from_slice(&section);
}

fn write_region(out: &mut Vec<u8>, region: &RawRegion) {
    write_string(out, &region.name);
    match &region.body {
        RawRegionBody::Fsm(fsm) => {
            out.push(0);
            write_fsm(out, fsm);
        }
        RawRegionBody::BehaviorTree(root) => {
            out.push(1);
            write_bt_node(out, root);
        }
    }
}

fn write_fsm(out: &mut Vec<u8>, fsm: &RawFsmRegion) {
    write_optional_string(out, fsm.initial_state.as_deref());
    write_u32(out, fsm.states.len() as u32);
    for state in &fsm.states {
        write_string(out, &state.name);
        write_string_list(out, &state.on_enter);
        write_string_list(out, &state.on_update);
        write_string_list(out, &state.on_exit);
        write_optional_string(out, state.body.as_deref());
        write_optional_status(out, state.terminal);
    }
    write_u32(out, fsm.transitions.len() as u32);
    for transition in &fsm.transitions {
        write_string(out, &transition.from);
        write_string(out, &transition.to);
        out.extend_from_slice(&transition.priority.to_le_bytes());
        out.extend_from_slice(&transition.delay.to_le_bytes());
        write_optional_string(out, transition.condition.as_deref());
        write_optional_string(out, transition.guard.as_deref());
        write_optional_status(out, transition.on_status);
    }
}

fn write_bt_node(out: &mut Vec<u8>, node: &RawBtNode) {
    out.push(node.kind as u8);
    write_optional_string(out, node.leaf_name.as_deref());
    out.push(node.parallel_policy as u8);
    out.push(node.abort_policy as u8);
    out.extend_from_slice(&node.repeat_count.to_le_bytes());
    out.extend_from_slice(&node.seconds.to_le_bytes());
    match &node.config {
        None => out.push(0),
        Some(config) => {
            out.push(1);
            write_u32(out, config.len() as u32);
            out.extend_from_slice(config);
        }
    }
    write_u32(out, node.children.len() as u32);
    for child in &node.children {
        write_bt_node(out, child);
    }
}

fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_string(out: &mut Vec<u8>, value: &str) {
    write_u32(out, value.len() as u32);
    out.extend_from_slice(value.as_bytes());
}

fn write_optional_string(out: &mut Vec<u8>, value: Option<&str>) {
    match value {
        None => out.push(0),
        Some(value) => {
            out.push(1);
            write_string(out, value);
        }
    }
}

fn write_string_list(out: &mut Vec<u8>, values: &[String]) {
    write_u32(out, values.len() as u32);
    for value in values {
        write_string(out, value);
    }
}

fn write_optional_status(out: &mut Vec<u8>, value: Option<LayerStatus>) {
    match value {
        None => out.push(0),
        Some(status) => {
            out.push(1);
            out.push(status as u8);
        }
    }
}
