//! Moving nodes of the loaded world in place of loading it again.

use acacia_core::Entity;
use acacia_ecs::{Transform2D, Transform3D};
use acacia_node::NodeData;
use acacia_node::load::{transform_2d_from_data, transform_from_data};
use acacia_render::ViewHistoryStore;

use super::ViewportRenderer;

/// A loaded node and the local poses its new data gives it, as the loader
/// reads them.
struct Move {
    entity: Entity,
    pose_3d: Option<Transform3D>,
    pose_2d: Option<Transform2D>,
}

impl ViewportRenderer {
    /// Show the loaded world with `nodes` at their new transforms, as a reload
    /// of the world with them would: nothing drawn keeps what it gathered
    /// before the move. False, with every node where it was, when a node is
    /// not one this world loaded, has a transform the loader refuses, or a
    /// package keeps something only a load starts over.
    #[doc(hidden)]
    pub fn move_nodes(&mut self, nodes: &[NodeData]) -> bool {
        let Some(moves) = nodes
            .iter()
            .map(|node| self.node_move(node))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let world = &mut self.app.world;
        if !self.extensions.iter().all(|extension| extension.start_over(world)) {
            return false;
        }
        for Move {
            entity,
            pose_3d,
            pose_2d,
        } in moves
        {
            // A teleport moves the node without the jump counting as motion.
            let moved = pose_3d
                .map_or(Ok(()), |pose| world.teleport_transform_3d(entity, pose))
                .and_then(|()| pose_2d.map_or(Ok(()), |pose| world.teleport_transform_2d(entity, pose)));
            if moved.is_err() {
                return false;
            }
        }
        self.frame_override = None;
        self.skipped_runtime_nodes.clear();
        self.cut_authored_cameras();
        self.invalidate_convergence();
        true
    }

    fn node_move(&self, node: &NodeData) -> Option<Move> {
        let world = &self.app.world;
        let entity = world.lookup_by_id(node.id)?;
        if !self.entity_to_node.contains_key(&entity) {
            return None;
        }
        let pose_3d = match &node.transform_3d {
            Some(transform) if world.get_component::<Transform3D>(entity).is_some() => {
                Some(transform_from_data(node.id, transform).ok()?)
            }
            Some(_) => return None,
            None => None,
        };
        let pose_2d = match &node.transform_2d {
            Some(transform) if world.get_component::<Transform2D>(entity).is_some() => {
                Some(transform_2d_from_data(node.id, transform).ok()?)
            }
            Some(_) => return None,
            None => None,
        };
        Some(Move {
            entity,
            pose_3d,
            pose_2d,
        })
    }

    /// Restart what the views of the world's own cameras gathered. The
    /// editor's cameras go on, as they do over a load of the world.
    fn cut_authored_cameras(&mut self) {
        let editor_2d = self.view_2d.as_ref().map(|view| view.camera());
        let Some(mut store) = self.app.world.get_resource_mut::<ViewHistoryStore>() else {
            return;
        };
        let authored: Vec<Entity> = store
            .states()
            .filter_map(|(key, _)| key.camera)
            .filter(|camera| *camera != self.camera && Some(*camera) != editor_2d)
            .collect();
        for camera in authored {
            store.cut_camera(camera);
        }
    }
}
