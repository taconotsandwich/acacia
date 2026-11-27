//! The layers an animation graph stacks on its output, and the bone mask of one of
//! them. Both read the graph document, so a card edit, an undo and a build all show
//! here with nothing to keep in step.

use std::collections::HashSet;
use std::path::Path;

use acacia_animation3d::Skeleton;
use acacia_animation3d::graph::authoring::AnimationGraphDescriptorKeys as Keys;
use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_graph::{
    EdgeId, GraphCommand, GraphDocument, GraphEdge, GraphEndpoint, GraphNode, GraphValue, NodeId,
};

use crate::pose_preview::{PoseMaskBone, PoseMaskView, PosePreviewFrame};
use crate::project::inspect_skeleton;
use acacia_editor::state::SkeletonPoseView;
use acacia_graph_editor::graph_authoring::GraphEditorSnapshot;

/// What a row of the stack does to the pose beneath it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PoseLayerKind {
    /// Blends another pose over it, through a mask.
    Layer,
    /// Adds another pose's difference from the rest pose to it.
    Additive,
    /// Plays montages over it, through a mask.
    Slot,
    /// Nothing: the stack starts here.
    Base,
}

/// One row of the stack an output evaluates, the row nearest the output first.
#[derive(Clone, Debug, PartialEq)]
pub struct PoseLayerRow {
    pub node: NodeId,
    pub kind: PoseLayerKind,
    pub title: String,
    /// The title of the node whose pose this layer brings in.
    pub source: Option<String>,
    /// The name of the parameter that scales this layer.
    pub alpha: Option<String>,
    /// How many weights this layer's mask holds, if it takes a mask.
    pub mask: Option<usize>,
    /// The edge taking this row's pose to the row above it, or to the output.
    into: EdgeId,
}

/// The ports that put a node in a stack. Any other node is where a stack starts.
struct LayerPorts {
    kind: PoseLayerKind,
    base: &'static str,
    source: Option<&'static str>,
}

fn layer_ports(node: &GraphNode) -> Option<LayerPorts> {
    Some(match node.kind.key.as_str() {
        Keys::NODE_LAYER_BLEND => LayerPorts {
            kind: PoseLayerKind::Layer,
            base: Keys::PORT_LAYER_BLEND_BASE,
            source: Some(Keys::PORT_LAYER_BLEND_OVERLAY),
        },
        Keys::NODE_ADDITIVE_BLEND => LayerPorts {
            kind: PoseLayerKind::Additive,
            base: Keys::PORT_ADDITIVE_BLEND_BASE,
            source: Some(Keys::PORT_ADDITIVE_BLEND_ADDITIVE),
        },
        Keys::NODE_MONTAGE_SLOT => LayerPorts {
            kind: PoseLayerKind::Slot,
            base: Keys::PORT_MONTAGE_SLOT_SOURCE,
            source: None,
        },
        _ => return None,
    })
}

fn port_endpoint(node: &GraphNode, key: &str) -> Option<GraphEndpoint> {
    let port = node
        .ports
        .iter()
        .find(|port| port.definition.key.as_str() == key)?;
    Some(GraphEndpoint {
        node: node.id,
        port: Some(port.id),
    })
}

fn input_edge<'a>(
    document: &'a GraphDocument,
    node: &GraphNode,
    key: &str,
) -> Option<&'a GraphEdge> {
    let to = port_endpoint(node, key)?;
    document.edges.iter().find(|edge| edge.to == to)
}

fn property<'a>(node: &'a GraphNode, key: &str) -> Option<&'a GraphValue> {
    node.properties
        .iter()
        .find_map(|(held, value)| (held.as_str() == key).then_some(value))
}

/// The stack feeding the graph's output, as far as layers lead.
pub fn pose_layer_stack(graph: &GraphEditorSnapshot) -> Vec<PoseLayerRow> {
    let document = &graph.document;
    let title = |node: &GraphNode| node_title(graph, node);
    let Some(output) = document
        .nodes
        .iter()
        .find(|node| node.kind.key.as_str() == Keys::NODE_OUTPUT)
    else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    let mut edge = input_edge(document, output, Keys::PORT_OUTPUT_INPUT);
    while let Some((into, node)) =
        edge.and_then(|edge| Some((edge, document.node(edge.from.node)?)))
    {
        if !seen.insert(node.id) {
            break;
        }
        let ports = layer_ports(node);
        let source = ports
            .as_ref()
            .and_then(|ports| input_edge(document, node, ports.source?))
            .and_then(|edge| document.node(edge.from.node))
            .map(title);
        let alpha = match property(node, Keys::PROPERTY_ALPHA_PARAM) {
            Some(GraphValue::Variable(id)) => document
                .variables
                .iter()
                .find(|variable| variable.id == *id)
                .map(|variable| variable.name.clone()),
            _ => None,
        };
        rows.push(PoseLayerRow {
            node: node.id,
            kind: ports
                .as_ref()
                .map_or(PoseLayerKind::Base, |ports| ports.kind),
            title: title(node),
            source,
            alpha: ports.as_ref().and(alpha),
            mask: takes_mask(node).then(|| mask_weights(node).len()),
            into: into.id,
        });
        edge = ports.and_then(|ports| input_edge(document, node, ports.base));
    }
    rows
}

/// What swaps the layer at `upper` with the layer beneath it, so that
/// `D <- X <- Y <- U` becomes `D <- Y <- X <- U`. `D` is the row above or the
/// output, and `U` is whatever `Y` was layered on, if anything.
pub(crate) fn swap_pose_layers(
    document: &GraphDocument,
    stack: &[PoseLayerRow],
    upper: usize,
) -> Result<Vec<GraphCommand>, String> {
    let (Some(x), Some(y)) = (stack.get(upper), stack.get(upper + 1)) else {
        return Err("There is no layer to swap this one with.".into());
    };
    if x.kind == PoseLayerKind::Base || y.kind == PoseLayerKind::Base {
        return Err("The stack starts from its base, which stays last.".into());
    }
    let edge = |id: EdgeId| {
        document
            .edges
            .iter()
            .find(|edge| edge.id == id)
            .ok_or("The stack changed while it was being edited.")
    };
    let into_d = edge(x.into)?;
    let into_x = edge(y.into)?;
    let into_y = stack
        .get(upper + 2)
        .map(|below| edge(below.into))
        .transpose()?;
    let y_node = document
        .node(y.node)
        .ok_or("The stack changed while it was being edited.")?;
    let y_base = layer_ports(y_node)
        .and_then(|ports| port_endpoint(y_node, ports.base))
        .ok_or("The stack changed while it was being edited.")?;
    let wire = |from: &GraphEndpoint, to: &GraphEndpoint| GraphCommand::Connect {
        edge: GraphEdge {
            id: EdgeId::new(),
            from: *from,
            to: *to,
            ..into_d.clone()
        },
    };
    let mut commands = vec![
        GraphCommand::Disconnect { edge: into_d.id },
        GraphCommand::Disconnect { edge: into_x.id },
    ];
    commands.extend(into_y.map(|edge| GraphCommand::Disconnect { edge: edge.id }));
    commands.push(wire(&into_x.from, &into_d.to));
    commands.push(wire(&into_d.from, &y_base));
    commands.extend(into_y.map(|edge| wire(&edge.from, &into_x.to)));
    Ok(commands)
}

pub(crate) fn takes_mask(node: &GraphNode) -> bool {
    matches!(
        node.kind.key.as_str(),
        Keys::NODE_LAYER_BLEND | Keys::NODE_MONTAGE_SLOT
    )
}

/// The weights a node's mask holds, by bone index.
pub(crate) fn mask_weights(node: &GraphNode) -> Vec<f64> {
    let Some(GraphValue::List(list)) = property(node, Keys::PROPERTY_MASK_WEIGHTS) else {
        return Vec::new();
    };
    list.values
        .iter()
        .map(|value| match value {
            GraphValue::F64(weight) => *weight,
            GraphValue::I64(weight) => *weight as f64,
            GraphValue::U64(weight) => *weight as f64,
            _ => 0.0,
        })
        .collect()
}

/// The skeleton `document` is authored for, as its build imported it.
pub(crate) fn read_pose_skeleton(
    document: &GraphDocument,
    root: &Path,
    target: &ImportTarget,
) -> Result<SkeletonPoseView, String> {
    let held = document
        .settings
        .iter()
        .find_map(|(key, value)| (key.as_str() == Keys::PROPERTY_SKELETON).then_some(value));
    let id = match held {
        Some(GraphValue::Asset(asset)) if asset.asset != AssetId::NIL => asset.asset,
        _ => return Err("Set this graph's skeleton to edit a mask.".into()),
    };
    let store = ProjectImportStore::open(root).map_err(|error| error.to_string())?;
    let bytes = store
        .read_output(target, id)
        .map_err(|error| error.to_string())?
        .ok_or("This graph's skeleton has no imported artifact.")?;
    let skeleton: Skeleton = acacia_animation3d::asset_codec::decode(&bytes)
        .map_err(|error| format!("This graph's skeleton does not load: {error}"))?;
    inspect_skeleton(&skeleton)
}

/// The mask of one node being edited against the graph's skeleton. The weights
/// stay in the document; this holds what the document does not say.
#[derive(Debug)]
pub struct PoseMaskEditor {
    asset_id: AssetId,
    node: NodeId,
    skeleton: Result<SkeletonPoseView, String>,
    selected: Option<usize>,
}

impl PoseMaskEditor {
    pub(crate) fn new(
        asset_id: AssetId,
        node: NodeId,
        skeleton: Result<SkeletonPoseView, String>,
    ) -> Self {
        Self {
            asset_id,
            node,
            skeleton,
            selected: None,
        }
    }

    pub(crate) fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    pub(crate) fn node(&self) -> NodeId {
        self.node
    }

    /// A rebuilt skeleton keeps the selection only if it still has that bone.
    pub(crate) fn set_skeleton(&mut self, skeleton: Result<SkeletonPoseView, String>) {
        let count = skeleton.as_ref().map_or(0, |pose| pose.bones.len());
        self.selected = self.selected.filter(|bone| *bone < count);
        self.skeleton = skeleton;
    }

    fn pose(&self) -> Result<&SkeletonPoseView, String> {
        self.skeleton.as_ref().map_err(Clone::clone)
    }

    pub(crate) fn select(&mut self, bone: usize) -> Result<(), String> {
        if bone >= self.pose()?.bones.len() {
            return Err("The skeleton has no such bone.".into());
        }
        self.selected = Some(bone);
        Ok(())
    }

    /// `held` as a list with one weight per bone, which is what a mask must be:
    /// evaluation leaves a bone past the list without a pose. A bone without a
    /// weight takes the layer whole, as a node without a mask does.
    pub(crate) fn full_weights(&self, held: &[f64]) -> Result<Vec<f64>, String> {
        let mut weights = held.to_vec();
        weights.resize(self.pose()?.bones.len(), 1.0);
        Ok(weights)
    }

    /// Every bone beneath `bone`.
    pub(crate) fn below(&self, bone: usize) -> Result<Vec<usize>, String> {
        let bones = &self.pose()?.bones;
        let mut covered = vec![false; bones.len()];
        let mut below = Vec::new();
        for entry in bones.iter().skip(bone + 1) {
            if entry
                .parent
                .is_some_and(|parent| parent == bone || covered[parent])
            {
                covered[entry.index] = true;
                below.push(entry.index);
            }
        }
        Ok(below)
    }

    /// What the panel and viewport show, while `graph` holds the node.
    pub(crate) fn view(&self, graph: &GraphEditorSnapshot) -> Option<PoseMaskView> {
        if graph.asset_id != self.asset_id {
            return None;
        }
        let node = graph.document.node(self.node)?;
        let title = node_title(graph, node);
        let held = mask_weights(node);
        let pose = match &self.skeleton {
            Ok(pose) => pose,
            Err(error) => {
                return Some(PoseMaskView {
                    asset_id: self.asset_id,
                    node: self.node.uuid(),
                    title,
                    status: error.clone(),
                    bones: Vec::new(),
                    rest: None,
                });
            }
        };
        let mut depths: Vec<usize> = Vec::with_capacity(pose.bones.len());
        let mut parents = HashSet::new();
        for bone in &pose.bones {
            let depth = bone.parent.map_or(0, |parent| depths[parent] + 1);
            depths.push(depth);
            parents.extend(bone.parent);
        }
        Some(PoseMaskView {
            asset_id: self.asset_id,
            node: self.node.uuid(),
            title,
            status: mask_status(held.len(), pose.bones.len()),
            bones: pose
                .bones
                .iter()
                .map(|bone| PoseMaskBone {
                    index: bone.index,
                    name: bone.path.last().cloned().unwrap_or_default(),
                    depth: depths[bone.index],
                    weight: held.get(bone.index).copied().unwrap_or(1.0),
                    has_children: parents.contains(&bone.index),
                    selected: self.selected == Some(bone.index),
                })
                .collect(),
            rest: Some(PosePreviewFrame {
                parents: pose.bones.iter().map(|bone| bone.parent).collect(),
                model_matrices: pose.bones.iter().map(|bone| bone.rest_model).collect(),
                bounds_min: pose.bounds_min,
                bounds_max: pose.bounds_max,
            }),
        })
    }
}

fn node_title(graph: &GraphEditorSnapshot, node: &GraphNode) -> String {
    graph
        .schema
        .as_ref()
        .and_then(|schema| {
            schema
                .nodes
                .iter()
                .find(|kind| kind.reference.key == node.kind.key)
        })
        .map_or_else(|| node.kind.key.to_string(), |kind| kind.title.clone())
}

fn mask_status(held: usize, bones: usize) -> String {
    if held == 0 {
        "No mask: every bone takes this layer whole.".into()
    } else if held < bones {
        format!(
            "This mask holds {held} weights for {bones} bones, and a bone past them keeps \
             no pose. Any edit here gives the rest a weight of 1."
        )
    } else if held > bones {
        format!("This mask holds {held} weights for {bones} bones. Any edit here drops the extra.")
    } else {
        "A weight scales this layer's alpha on its bone.".into()
    }
}
