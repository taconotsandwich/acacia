//! Authoring choice resolution for `"acacia.animation2d"` graph documents.

use acacia_graph::{GraphChoice, GraphCompileError, GraphDiagnostics, GraphDocument};

use crate::graph::descriptor::AnimationNode2DDescriptor;

use super::keys::AnimationGraph2DDescriptorKeys as Keys;
use super::lower::{lower, read_state_list, string_or};

#[derive(Debug, thiserror::Error)]
pub enum AnimationGraph2DChoicesError {
    #[error("a 2D Animation Graph offers no '{0}'")]
    UnknownSource(String),
    #[error("{}", .0.message)]
    InvalidGraph(#[source] Box<GraphCompileError>),
}

/// Resolves editor choices (`parameters`, `slots`, `tags`, `channels`, `states`)
/// from an authored `"acacia.animation2d"` graph document.
pub fn graph_choices_2d(
    graph: &GraphDocument,
    source: &str,
    filter: Option<&str>,
) -> Result<Vec<GraphChoice>, AnimationGraph2DChoicesError> {
    match source {
        "parameters" => Ok(parameters(graph, filter)),
        "slots" => Ok(slots(graph)),
        "tags" => tags(graph),
        "channels" => channels(graph),
        "states" => states(graph, filter),
        other => Err(AnimationGraph2DChoicesError::UnknownSource(other.to_owned())),
    }
}

fn named(name: String) -> GraphChoice {
    GraphChoice {
        value: name.clone(),
        label: name,
    }
}

fn parameters(graph: &GraphDocument, filter: Option<&str>) -> Vec<GraphChoice> {
    let mut vars: Vec<_> = graph
        .variables
        .iter()
        .filter(|v| {
            let kind = match v.data_type.key.as_str() {
                Keys::TYPE_FLOAT => Some("float"),
                Keys::TYPE_BOOL => Some("bool"),
                Keys::TYPE_INT => Some("int"),
                Keys::TYPE_TRIGGER => Some("trigger"),
                _ => None,
            };
            kind.is_some() && (filter.is_none() || filter == kind)
        })
        .collect();
    vars.sort_by_key(|v| v.order);
    vars.into_iter().map(|v| named(v.name.clone())).collect()
}

fn slots(graph: &GraphDocument) -> Vec<GraphChoice> {
    let mut names: Vec<_> = graph
        .nodes
        .iter()
        .filter(|n| n.kind.key.as_str() == Keys::NODE_MONTAGE_SLOT)
        .filter_map(|n| string_or(n, Keys::PROPERTY_SLOT_NAME, "").ok())
        .filter(|s| !s.is_empty())
        .collect();
    names.sort();
    names.dedup();
    names.into_iter().map(named).collect()
}

fn tags(graph: &GraphDocument) -> Result<Vec<GraphChoice>, AnimationGraph2DChoicesError> {
    let mut names = Vec::new();
    for node in &graph.nodes {
        if node.kind.key.as_str() == Keys::NODE_PLAYBACK_CHANNEL {
            let states = read_state_list(node).map_err(|diag| {
                let message = diag.message.clone();
                let mut diagnostics = GraphDiagnostics::new();
                diagnostics.push(*diag);
                AnimationGraph2DChoicesError::InvalidGraph(Box::new(GraphCompileError { message, diagnostics }))
            })?;
            names.extend(states.into_iter().flat_map(|(_, tags)| tags));
        }
    }
    names.sort();
    names.dedup();
    Ok(names.into_iter().map(named).collect())
}

fn channels(graph: &GraphDocument) -> Result<Vec<GraphChoice>, AnimationGraph2DChoicesError> {
    let lowered = lower(graph).map_err(|err| AnimationGraph2DChoicesError::InvalidGraph(Box::new(err)))?;
    Ok(lowered
        .descriptor
        .nodes
        .iter()
        .filter(|n| matches!(n, AnimationNode2DDescriptor::PlaybackChannel { .. }))
        .map(|n| GraphChoice {
            value: n.id().0.to_string(),
            label: format!("Channel {}", n.id().0),
        })
        .collect())
}

fn states(graph: &GraphDocument, channel: Option<&str>) -> Result<Vec<GraphChoice>, AnimationGraph2DChoicesError> {
    let lowered = lower(graph).map_err(|err| AnimationGraph2DChoicesError::InvalidGraph(Box::new(err)))?;
    let Some(channel) = channel else {
        return Ok(Vec::new());
    };
    Ok(lowered
        .descriptor
        .nodes
        .iter()
        .filter_map(|n| match n {
            AnimationNode2DDescriptor::PlaybackChannel { id, states } if id.0.to_string() == channel => Some(states),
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
