//! What the inverse kinematics panel shows of the graph node it follows: the
//! fields, what is wrong with them, and the pose they solve to.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_animation3d::Skeleton3D;
use acacia_animation3d::graph::authoring::{
    AnimationGraphDescriptorKeys as Keys, ik_issues, ik_preview_limit, ik_rows, ik_skeleton, ik_solve, ik_title,
    is_ik_node,
};
pub use acacia_animation3d::graph::authoring::{IKEdit, IKHandle, IKIssue, IKRow, IKRowKind};
use acacia_core::AssetId;
use acacia_graph::{GraphElementId, GraphNode, NodeId, VariableId};

use crate::retarget_authoring::{RetargetPoseFrame, pose_frame};
use acacia_editor::state::SkeletonPoseView;
use acacia_graph_editor::graph_authoring::GraphEditorSnapshot;

/// A graph variable a row can bind to.
#[derive(Clone, Debug, PartialEq)]
pub struct IKVariableOption {
    pub id: VariableId,
    pub name: String,
    pub data_type: String,
}

/// The solved pose, in the model space of its skeleton.
#[derive(Clone, Debug, PartialEq)]
pub struct IKPosePreview {
    pub frame: RetargetPoseFrame,
    /// The bones the node names.
    pub bones: Vec<usize>,
    /// The targets and poles a drag can move.
    pub handles: Vec<IKHandle>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct IKPanelView {
    pub asset_id: AssetId,
    pub revision: u64,
    /// Rises with every change the graph's revision does not count: a moved
    /// target, a skeleton read again.
    pub preview_revision: u64,
    pub skeleton: Option<AssetId>,
    /// The bones of that skeleton, once it reads.
    pub bones: Option<Arc<SkeletonPoseView>>,
    pub variables: Vec<IKVariableOption>,
    /// The selected node, when it is one this panel edits.
    pub node: Option<NodeId>,
    pub title: String,
    pub rows: Vec<IKRow>,
    pub issues: Vec<IKIssue>,
    /// What the preview cannot show of this node.
    pub limit: Option<&'static str>,
    pub pose: Option<IKPosePreview>,
    /// Targets moved in the preview and not kept in the document.
    pub moved: BTreeMap<VariableId, [f64; 3]>,
}

/// The skeleton a graph's panel solves against.
#[derive(Debug)]
pub(crate) struct IKSkeleton {
    pub id: AssetId,
    pub skeleton: Skeleton3D,
    pub pose: Arc<SkeletonPoseView>,
}

/// The primary selection of `graph`, when it is an inverse kinematics node.
pub fn selected_ik_node(graph: &GraphEditorSnapshot) -> Option<&GraphNode> {
    match &graph.view.primary {
        Some(GraphElementId::Node(id)) => graph.document.node(*id).filter(|node| is_ik_node(node)),
        _ => None,
    }
}

pub(crate) struct IKPanelInput<'a> {
    pub graph: &'a GraphEditorSnapshot,
    pub skeleton: Option<&'a IKSkeleton>,
    pub skeleton_error: Option<&'a str>,
    pub moved: &'a BTreeMap<VariableId, [f64; 3]>,
    pub preview_revision: u64,
}

pub(crate) fn panel_view(input: IKPanelInput<'_>) -> IKPanelView {
    let graph = input.graph;
    let document = &graph.document;
    let named = ik_skeleton(document);
    let skeleton = input.skeleton.filter(|loaded| Some(loaded.id) == named);
    let mut view = IKPanelView {
        asset_id: graph.asset_id,
        revision: graph.revision,
        preview_revision: input.preview_revision,
        skeleton: named,
        bones: skeleton.map(|loaded| loaded.pose.clone()),
        variables: document
            .variables
            .iter()
            .map(|variable| IKVariableOption {
                id: variable.id,
                name: variable.name.clone(),
                data_type: variable.data_type.key.to_string(),
            })
            .collect(),
        node: None,
        title: String::new(),
        rows: Vec::new(),
        issues: Vec::new(),
        limit: None,
        pose: None,
        moved: input.moved.clone(),
    };
    let Some(node) = selected_ik_node(graph) else {
        return view;
    };
    view.node = Some(node.id);
    view.title = ik_title(node);
    view.rows = ik_rows(node);
    view.limit = ik_preview_limit(node);
    view.issues = ik_issues(document, node, skeleton.map(|loaded| &loaded.skeleton));
    if let Some(message) = input.skeleton_error {
        view.issues.push(IKIssue {
            path: Keys::PROPERTY_SKELETON.into(),
            message: message.to_owned(),
        });
    }
    // The compiler's word, for whatever the rules above have no name for.
    if view.issues.is_empty() {
        let here = Some(GraphElementId::Node(node.id));
        let compiled = graph.diagnostics.iter().filter(|found| found.element == here);
        view.issues.extend(compiled.map(|found| IKIssue {
            path: String::new(),
            message: found.message.clone(),
        }));
    }
    view.pose = skeleton.and_then(|loaded| preview(graph, node, loaded, input.moved, &mut view));
    view
}

/// What the node does to the rest pose. A configuration that cannot solve shows
/// the rest pose, with the reason beside its fields.
fn preview(
    graph: &GraphEditorSnapshot,
    node: &GraphNode,
    loaded: &IKSkeleton,
    moved: &BTreeMap<VariableId, [f64; 3]>,
    view: &mut IKPanelView,
) -> Option<IKPosePreview> {
    let (pose, bones, handles) = match ik_solve(&graph.document, node, &loaded.skeleton, moved) {
        Ok(solve) => (solve.pose, solve.bones, solve.handles),
        Err(error) => {
            if view.issues.is_empty() {
                view.issues.push(IKIssue {
                    path: String::new(),
                    message: error.to_string(),
                });
            }
            (
                acacia_animation3d::engine::skeleton_rest_pose(&loaded.skeleton).to_vec(),
                Vec::new(),
                Vec::new(),
            )
        }
    };
    match pose_frame(&loaded.skeleton, &pose) {
        Ok(frame) => Some(IKPosePreview {
            frame,
            bones,
            handles,
            bounds_min: loaded.pose.bounds_min,
            bounds_max: loaded.pose.bounds_max,
        }),
        Err(error) => {
            view.issues.push(IKIssue {
                path: String::new(),
                message: error.to_string(),
            });
            None
        }
    }
}
