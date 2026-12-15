//! What an Animation Graph offers the fields of tasks that reference it. Tasks
//! name parameters, slots and tags by text, and channels and states by the ids
//! lowering gives them, so each choice's value is what the task's field holds.

use acacia_graph::{GraphChoice, GraphCompileFailure, GraphDiagnostics, GraphDocument};

use super::complex;
use super::keys::AnimationGraphDescriptorKeys as Keys;
use super::lower::lower;
use super::values::string_or;
use crate::graph::descriptor::AnimationNodeDescriptor;

/// Error returned when resolving authoring choices from an Animation Graph.
#[derive(Debug, thiserror::Error)]
pub enum AnimationGraphChoicesError {
    #[error("an Animation Graph offers no '{0}'")]
    UnknownSource(String),
    #[error("{}", .0.message)]
    InvalidGraph(#[source] Box<GraphCompileFailure>),
}

/// What `source` offers in `graph`, narrowed by `filter`. Sources are
/// `parameters`, filtered by kind (`float`, `bool`, `int`, `vector3`, `trigger`);
/// `slots`; `tags`; `channels`; and `states`, filtered by channel id.
pub fn graph_choices(
    graph: &GraphDocument,
    source: &str,
    filter: Option<&str>,
) -> Result<Vec<GraphChoice>, AnimationGraphChoicesError> {
    match source {
        "parameters" => Ok(parameters(graph, filter)),
        "slots" => Ok(slots(graph)),
        "tags" => tags(graph),
        "channels" => channels(graph),
        "states" => states(graph, filter),
        other => Err(AnimationGraphChoicesError::UnknownSource(other.to_owned())),
    }
}

fn named(name: String) -> GraphChoice {
    GraphChoice {
        value: name.clone(),
        label: name,
    }
}

/// Every variable of the asked kind. Authoring may leave one without a default,
/// and a task can name it all the same.
fn parameters(graph: &GraphDocument, filter: Option<&str>) -> Vec<GraphChoice> {
    let mut variables: Vec<_> = graph
        .variables
        .iter()
        .filter(|variable| {
            let kind = parameter_kind(variable.data_type.key.as_str());
            kind.is_some() && (filter.is_none() || filter == kind)
        })
        .collect();
    variables.sort_by_key(|variable| variable.order);
    variables
        .into_iter()
        .map(|variable| named(variable.name.clone()))
        .collect()
}

fn parameter_kind(data_type: &str) -> Option<&'static str> {
    match data_type {
        Keys::TYPE_FLOAT => Some("float"),
        Keys::TYPE_BOOL => Some("bool"),
        Keys::TYPE_INT => Some("int"),
        Keys::TYPE_VEC3 => Some("vector3"),
        Keys::TYPE_TRIGGER => Some("trigger"),
        _ => None,
    }
}

/// Every slot a montage node names. One still being authored names none yet.
fn slots(graph: &GraphDocument) -> Vec<GraphChoice> {
    let mut names: Vec<_> = graph
        .nodes
        .iter()
        .filter(|node| node.kind.key.as_str() == Keys::NODE_MONTAGE_SLOT)
        .filter_map(|node| string_or(node, Keys::PROPERTY_SLOT_NAME, "").ok())
        .filter(|name| !name.is_empty())
        .collect();
    names.sort();
    names.dedup();
    names.into_iter().map(named).collect()
}

/// Every tag a channel's states declare.
fn tags(graph: &GraphDocument) -> Result<Vec<GraphChoice>, AnimationGraphChoicesError> {
    let mut names = Vec::new();
    for node in &graph.nodes {
        if node.kind.key.as_str() == Keys::NODE_PLAYBACK_CHANNEL {
            let states = complex::states(node).map_err(|diagnostic| {
                let message = diagnostic.message.clone();
                let mut diagnostics = GraphDiagnostics::new();
                diagnostics.push(*diagnostic);
                AnimationGraphChoicesError::InvalidGraph(Box::new(GraphCompileFailure { message, diagnostics }))
            })?;
            names.extend(states.into_iter().flat_map(|state| state.tags));
        }
    }
    names.sort();
    names.dedup();
    Ok(names.into_iter().map(named).collect())
}

/// Channel ids exist only once the graph lowers, so a graph that does not lower
/// cannot say which it has.
fn channels(graph: &GraphDocument) -> Result<Vec<GraphChoice>, AnimationGraphChoicesError> {
    let lowered = lower(graph).map_err(|failure| AnimationGraphChoicesError::InvalidGraph(Box::new(failure)))?;
    Ok(lowered
        .descriptor
        .nodes
        .iter()
        .filter(|node| matches!(node, AnimationNodeDescriptor::PlaybackChannel { .. }))
        .map(|node| GraphChoice {
            value: node.id().0.to_string(),
            label: format!("Channel {}", node.id().0),
        })
        .collect())
}

fn states(graph: &GraphDocument, channel: Option<&str>) -> Result<Vec<GraphChoice>, AnimationGraphChoicesError> {
    let lowered = lower(graph).map_err(|failure| AnimationGraphChoicesError::InvalidGraph(Box::new(failure)))?;
    let Some(channel) = channel else {
        return Ok(Vec::new());
    };
    Ok(lowered
        .descriptor
        .nodes
        .iter()
        .filter_map(|node| match node {
            AnimationNodeDescriptor::PlaybackChannel { id, states } if id.0.to_string() == channel => Some(states),
            _ => None,
        })
        .flatten()
        .enumerate()
        .map(|(index, state)| GraphChoice {
            value: index.to_string(),
            label: state.name.clone(),
        })
        .collect())
}
