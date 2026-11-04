//! The pose one inverse kinematics node solves to from the rest pose, through
//! the runtime's own lowering and evaluation. It runs outside any world, so it
//! can fire nothing a game would see.

use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_graph::{
    EdgeId, GraphDiagnostics, GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphNode,
    GraphValue, OpaqueTable, PortDirection, PropertyMap, VariableId, descriptor,
};

use super::super::compiler::check;
use super::super::keys::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, animation_graph_domain,
};
use super::super::schema::node_kind;
use super::form::{IkRowKind, ik_rows};
use crate::graph::descriptor::compile_descriptor;
use crate::graph::eval::{EvalContext, evaluate};
use crate::graph::parameter::AnimationParameters;
use crate::pose::PoseArena;
use crate::skeleton::{BoneTransform, Skeleton};

/// A long enough step that a node easing toward its target arrives in one
/// evaluation.
const SETTLE_SECONDS: f32 = 1000.0;

/// A vector variable that places a target or pole, and where it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct IkHandle {
    pub variable: VariableId,
    pub label: String,
    pub position: [f32; 3],
}

/// What a node does to the rest pose.
#[derive(Clone, Debug, PartialEq)]
pub struct IkSolve {
    /// Parent-relative transforms of every bone.
    pub pose: Vec<BoneTransform>,
    pub handles: Vec<IkHandle>,
    /// The bones the node names, each once.
    pub bones: Vec<usize>,
}

/// Solves `node` from the rest pose of `skeleton`, reading each variable in
/// `targets` as that position instead of its default.
pub fn ik_solve(
    document: &GraphDocument,
    node: &GraphNode,
    skeleton: &Skeleton,
    targets: &BTreeMap<VariableId, [f64; 3]>,
) -> Result<IkSolve, String> {
    let mut reduced = reduced_document(document, node)?;
    for variable in &mut reduced.variables {
        if let Some(target) = targets.get(&variable.id) {
            variable.default_value = Some(GraphValue::Vec3(*target));
        }
    }
    let lowered = check(&reduced, &mut GraphDiagnostics::new()).map_err(|failure| {
        failure
            .diagnostics
            .as_slice()
            .first()
            .map_or(failure.message.clone(), |diagnostic| {
                diagnostic.message.clone()
            })
    })?;
    let graph = compile_descriptor(&lowered.descriptor).map_err(|error| error.to_string())?;
    let context = EvalContext {
        sampling: Default::default(),
        delta_time: SETTLE_SECONDS,
        skeleton,
        asset_server: None,
        physics_world: None,
        entity_global: None,
        active_montages: None,
        motion_match_lod_config: None,
        motion_match_lod_level: 0,
        motion_match_async_queries: None,
        entity: Entity::new(0, 1),
        frames_elapsed: 1,
    };
    let params = AnimationParameters::new(&graph.parameter_layout);
    let mut arena = PoseArena::new(graph.max_concurrent_poses, skeleton.bone_count);
    let mut state = vec![0; graph.state_size as usize];
    let output = evaluate(&graph.nodes, &mut state, &params, &mut arena, &context)
        .ok_or("The node has no output pose.")?;
    let (handles, bones) = marks(&reduced, node);
    Ok(IkSolve {
        pose: arena.slot(output).transforms.clone(),
        handles,
        bones,
    })
}

/// The document's settings and variables with only the rest pose, `node` and
/// the output, so nothing else in the graph has to compile.
fn reduced_document(document: &GraphDocument, node: &GraphNode) -> Result<GraphDocument, String> {
    let mut reduced = GraphDocument::new(
        GraphId::new(),
        animation_graph_domain(),
        ANIMATION_GRAPH_DOMAIN_VERSION,
    );
    reduced.settings = document.settings.clone();
    reduced.variables = document.variables.clone();
    let rest = instantiate(Keys::NODE_REST_POSE)?;
    let output = instantiate(Keys::NODE_OUTPUT)?;
    let mut solved = node.clone();
    solved.parent = None;
    solved.order = None;
    let edge = |from: &GraphNode, to: &GraphNode| {
        Ok(GraphEdge {
            id: EdgeId::new(),
            kind: descriptor(Keys::EDGE_POSE).map_err(|error| error.to_string())?,
            from: GraphEndpoint {
                node: from.id,
                port: port(from, PortDirection::Output),
            },
            to: GraphEndpoint {
                node: to.id,
                port: port(to, PortDirection::Input),
            },
            order: None,
            properties: PropertyMap::new(),
            extensions: OpaqueTable::new(),
        })
    };
    let edges: Result<Vec<_>, String> = vec![edge(&rest, &solved), edge(&solved, &output)]
        .into_iter()
        .collect();
    reduced.edges = edges?;
    reduced.nodes = vec![rest, solved, output];
    Ok(reduced)
}

fn instantiate(kind: &str) -> Result<GraphNode, String> {
    node_kind(kind)
        .ok_or_else(|| format!("unknown node kind '{kind}'"))?
        .instantiate([0.0, 0.0], None)
        .map_err(|error| error.to_string())
}

fn port(node: &GraphNode, direction: PortDirection) -> Option<acacia_graph::PortId> {
    node.ports
        .iter()
        .find(|port| port.direction == direction)
        .map(|port| port.id)
}

/// The handles and bones the node's rows name. An orientation is not a place, so
/// the rotation target of an effector gets no handle.
fn marks(document: &GraphDocument, node: &GraphNode) -> (Vec<IkHandle>, Vec<usize>) {
    let mut handles: Vec<IkHandle> = Vec::new();
    let mut bones = Vec::new();
    for row in ik_rows(node) {
        match row.kind {
            IkRowKind::Bone => {
                if let Ok(bone) = row.value.parse::<usize>()
                    && !bones.contains(&bone)
                {
                    bones.push(bone);
                }
            }
            IkRowKind::Variable { data_type, .. }
                if data_type == Keys::TYPE_VEC3 && !row.path.ends_with("target_rotation_param") =>
            {
                let Some(variable) = row
                    .value
                    .parse::<VariableId>()
                    .ok()
                    .and_then(|id| document.variables.iter().find(|item| item.id == id))
                else {
                    continue;
                };
                let Some(GraphValue::Vec3([x, y, z])) = variable.default_value else {
                    continue;
                };
                if handles.iter().all(|handle| handle.variable != variable.id) {
                    handles.push(IkHandle {
                        variable: variable.id,
                        label: variable.name.clone(),
                        position: [x as f32, y as f32, z as f32],
                    });
                }
            }
            _ => {}
        }
    }
    (handles, bones)
}
