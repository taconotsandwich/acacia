use acacia_animation3d::graph::authoring::AnimationGraphDescriptorKeys as Keys;
use acacia_graph::{DescriptorKey, GraphCommand, GraphValue, NodeId};
use acacia_graph_editor::session::GraphEditing;
#[cfg(feature = "graph")]
use acacia_graph_editor::snapshot::GraphSnapshot;

use crate::pose_layers::{
    PoseMaskEditor, mask_weights, pose_layer_stack, read_pose_skeleton, swap_pose_layers,
    takes_mask,
};
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession,
    PreviewDisposition, PreviewEvent, PreviewHooks, PreviewSubject,
};
use acacia_editor::state::EditorPanelSnapshot;

use super::pose_preview::pose_preview_source;

const REFRESH: &[EditorRefreshHint] = &[EditorRefreshHint::Inspector];

/// A mask holds no work of its own: its weights are document edits, already
/// undoable, so a rebuild just rereads the skeleton and anything else ends it.
impl PreviewHooks for PoseMaskEditor {
    fn on_event(&mut self, event: PreviewEvent, session: &mut EditorSession) -> PreviewDisposition {
        if event != PreviewEvent::AssetReplaced {
            return PreviewDisposition::TearDown;
        }
        let Some(graph) = session
            .graphs()
            .graph_snapshot()
            .filter(|graph| graph.asset_id == self.asset_id())
        else {
            return PreviewDisposition::TearDown;
        };
        if graph.document.node(self.node()).is_none() {
            return PreviewDisposition::TearDown;
        }
        if let Some((root, target)) = pose_preview_source(session) {
            self.set_skeleton(read_pose_skeleton(&graph.document, &root, &target));
        }
        PreviewDisposition::Keep
    }

    fn project(&self, snapshot: &mut EditorPanelSnapshot) {
        let view = snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .and_then(|graph| self.view(graph));
        if let Some(view) = view {
            snapshot.extensions.insert(view);
        }
    }
}

/// The pose layers of the open animation graph and the bone mask of one of them.
pub trait PoseMaskEditing {
    /// Swap a layer of the graph's stack with its neighbour, as one undoable edit.
    fn move_pose_layer(&mut self, node: &str, up: bool) -> EditorCommandResult;

    /// Edit the mask of `node`, in place of any other.
    fn open_pose_mask(&mut self, node: &str) -> EditorCommandResult;

    fn close_pose_mask(&mut self) -> EditorCommandResult;

    fn select_pose_mask_bone(&mut self, bone: usize) -> EditorCommandResult;

    fn set_pose_mask_weight(&mut self, bone: usize, text: &str) -> EditorCommandResult;

    /// Give every bone beneath `bone` the weight `bone` has.
    fn spread_pose_mask_weight(&mut self, bone: usize) -> EditorCommandResult;

    fn fill_pose_mask(&mut self, weight: f64) -> EditorCommandResult;

    /// Take the node's mask away, so every bone takes the layer whole again.
    fn remove_pose_mask(&mut self) -> EditorCommandResult;
}

impl PoseMaskEditing for EditorSession {
    fn move_pose_layer(&mut self, node: &str, up: bool) -> EditorCommandResult {
        let Some(graph) = self.graphs().graph_snapshot() else {
            return failed("Open an animation graph to edit its layers.");
        };
        let stack = pose_layer_stack(&graph);
        let Some(index) = node
            .parse::<NodeId>()
            .ok()
            .and_then(|node| stack.iter().position(|row| row.node == node))
        else {
            return failed("This node is not in the graph's stack.");
        };
        let upper = if up {
            let Some(upper) = index.checked_sub(1) else {
                return failed("This layer is already the last one applied.");
            };
            upper
        } else {
            index
        };
        match swap_pose_layers(&graph.document, &stack, upper) {
            Ok(commands) => {
                self.graphs_mut()
                    .apply_graph_commands("Move Layer", commands)
                    .0
            }
            Err(message) => failed(message),
        }
    }

    fn open_pose_mask(&mut self, node: &str) -> EditorCommandResult {
        let (Some(graph), Some((root, target))) =
            (self.graphs().graph_snapshot(), pose_preview_source(self))
        else {
            return failed("Open an animation graph to edit a mask.");
        };
        let Some(model) = node
            .parse::<NodeId>()
            .ok()
            .and_then(|node| graph.document.node(node))
            .filter(|model| takes_mask(model))
        else {
            return failed("This node takes no mask.");
        };
        if let Some((owner, _)) = self.preview::<PoseMaskEditor>() {
            self.close_preview(owner);
        }
        let skeleton = read_pose_skeleton(&graph.document, &root, &target);
        self.open_preview(
            "pose-mask",
            PreviewSubject::Asset(graph.asset_id),
            Box::new(PoseMaskEditor::new(graph.asset_id, model.id, skeleton)),
        );
        done("Opened the mask.")
    }

    fn close_pose_mask(&mut self) -> EditorCommandResult {
        match self.preview::<PoseMaskEditor>() {
            Some((owner, _)) => self.close_preview(owner),
            None => failed("No mask is open."),
        }
    }

    fn select_pose_mask_bone(&mut self, bone: usize) -> EditorCommandResult {
        let Some((_, editor)) = self.preview_mut::<PoseMaskEditor>() else {
            return failed("No mask is open.");
        };
        match editor.select(bone) {
            Ok(()) => done("Selected the bone."),
            Err(message) => failed(message),
        }
    }

    fn set_pose_mask_weight(&mut self, bone: usize, text: &str) -> EditorCommandResult {
        let weight = match text.trim().parse::<f64>() {
            Ok(weight) if (0.0..=1.0).contains(&weight) => weight,
            _ => return failed("A bone's weight is a number from 0 to 1."),
        };
        edit_pose_mask(self, "Set Bone Weight", |_, weights| {
            *weights
                .get_mut(bone)
                .ok_or("The skeleton has no such bone.")? = weight;
            Ok(())
        })
    }

    fn spread_pose_mask_weight(&mut self, bone: usize) -> EditorCommandResult {
        edit_pose_mask(self, "Apply Weight Below", |editor, weights| {
            let weight = *weights.get(bone).ok_or("The skeleton has no such bone.")?;
            for below in editor.below(bone)? {
                weights[below] = weight;
            }
            Ok(())
        })
    }

    fn fill_pose_mask(&mut self, weight: f64) -> EditorCommandResult {
        edit_pose_mask(self, "Set All Bone Weights", |_, weights| {
            weights.fill(weight);
            Ok(())
        })
    }

    fn remove_pose_mask(&mut self) -> EditorCommandResult {
        let Some((_, editor)) = self.preview::<PoseMaskEditor>() else {
            return failed("No mask is open.");
        };
        let command = GraphCommand::SetNodeProperty {
            node: editor.node(),
            property: DescriptorKey::new(Keys::PROPERTY_MASK_WEIGHTS)
                .expect("the mask property's key is a descriptor key"),
            value: None,
        };
        self.graphs_mut()
            .apply_graph_commands("Remove Mask", vec![command])
            .0
    }
}

/// Write the open mask back with one weight per bone, as one undoable edit.
fn edit_pose_mask(
    session: &mut EditorSession,
    label: &str,
    edit: impl FnOnce(&PoseMaskEditor, &mut [f64]) -> Result<(), String>,
) -> EditorCommandResult {
    let Some((_, editor)) = session.preview::<PoseMaskEditor>() else {
        return failed("No mask is open.");
    };
    let node = editor.node();
    let held = session
        .graphs()
        .graph_snapshot()
        .and_then(|graph| graph.document.node(node).map(mask_weights))
        .unwrap_or_default();
    let weights = editor.full_weights(&held).and_then(|mut weights| {
        edit(editor, &mut weights)?;
        Ok(weights)
    });
    let weights = match weights {
        Ok(weights) => weights,
        Err(message) => return failed(message),
    };
    let (property, mut list) = match session
        .graphs()
        .authored_list(&node.to_string(), Keys::PROPERTY_MASK_WEIGHTS)
    {
        Ok((_, property, list)) => (property, list),
        Err(error) => return failed(error.to_string()),
    };
    list.values = weights.into_iter().map(GraphValue::F64).collect();
    let command = GraphCommand::SetNodeProperty {
        node,
        property,
        value: Some(GraphValue::List(list)),
    };
    session
        .graphs_mut()
        .apply_graph_commands(label, vec![command])
        .0
}

fn done(message: &str) -> EditorCommandResult {
    EditorCommandResult::succeeded(message, "animation", REFRESH.to_vec())
}

fn failed(message: impl Into<String>) -> EditorCommandResult {
    EditorCommandResult::failed(
        message,
        "animation",
        EditorCommandErrorKind::Validation,
        REFRESH.to_vec(),
    )
}
