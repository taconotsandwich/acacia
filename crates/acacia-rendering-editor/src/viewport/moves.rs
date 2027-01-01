//! Editing nodes of the loaded world in place of loading it again.

use acacia_binary::Value;
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{Disabled, Name, Transform2D, Transform3D, WorldTransform2D, WorldTransform3D};
use acacia_editor::state::DISABLED_COMPONENT_KEY;
use acacia_editor_host::world_view::canonicalize::canonicalize_node_file;
use acacia_node::file::{decode_component_fields, try_decode_component_payload};
use acacia_node::load::{NODE_FILE_FORMAT, transform_2d_from_data, transform_from_data};
use acacia_node::{
    COMPONENT_ENABLED_FIELD, COMPONENT_METADATA_TABLE, DeserializeFn, NodeComponentRegistry, NodeData, NodeFile,
    NodeHeader, NodeLoadPolicy, NodeSettings, collect_node_asset_references,
};
use acacia_render::ViewHistoryStore;

use super::ViewportRenderer;

/// The component of this package that nodes take new values of in place, as
/// each extension's `components_edited_in_place` names its own.
const WORLD_TEXT: &str = "acacia.render.TextRenderer";

/// A loaded node, the local poses its new data gives it, as the loader reads
/// them, and its name and active state where they differ from what it has.
struct Move {
    entity: Entity,
    name: Option<Name>,
    active: Option<bool>,
    pose_3d: Option<Transform3D>,
    pose_2d: Option<Transform2D>,
}

/// The new value of a component a loaded node has, decoded as the loader
/// decodes it.
struct ComponentEdit {
    entity: Entity,
    type_id: ComponentTypeId,
    deserialize: DeserializeFn,
    fields: Value,
    enabled: bool,
}

/// The new component values of some nodes.
#[derive(Default)]
struct ComponentEdits {
    edits: Vec<ComponentEdit>,
    /// Whether any value names an asset.
    name_assets: bool,
}

impl ViewportRenderer {
    /// Show the loaded world with `nodes` at their new transforms and with
    /// the names, active states and component values they hold, as a reload of
    /// the world with them would: nothing drawn keeps what it gathered before
    /// the edit. False when only a reload can: a node is not one this world
    /// loaded, has a value the loader refuses or a component no package lets
    /// the view edit in place, is turned on or off with such a component on it
    /// or below it, or a package keeps something only a load starts over. Every node is
    /// then as it was, unless the loader refuses a value only as it adds it.
    #[doc(hidden)]
    pub fn edit_nodes(&mut self, nodes: &[NodeData]) -> bool {
        let Some(moves) = nodes
            .iter()
            .map(|node| self.node_move(node))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let Some(components) = self.component_edits(nodes) else {
            return false;
        };
        let world = &mut self.app.world;
        if !self.extensions.iter().all(|extension| extension.start_over(world)) {
            return false;
        }
        for Move {
            entity,
            name,
            active,
            pose_3d,
            pose_2d,
        } in moves
        {
            if let Some(name) = name {
                world.add_component(entity, name);
            }
            if let Some(active) = active {
                world.set_active(entity, active);
            }
            // A teleport moves the node without the jump counting as motion.
            let moved = pose_3d
                .map_or(Ok(()), |pose| world.teleport_transform_3d(entity, pose))
                .and_then(|()| pose_2d.map_or(Ok(()), |pose| world.teleport_transform_2d(entity, pose)));
            if moved.is_err() {
                return false;
            }
        }
        for edit in &components.edits {
            if (edit.deserialize)(world, edit.entity, &edit.fields).is_err() {
                return false;
            }
            world.set_instance_enabled_by_id(edit.entity, edit.type_id, 0, edit.enabled);
        }
        if components.name_assets && self.load_named_assets().is_err() {
            return false;
        }
        self.frame_override = None;
        self.skipped_runtime_nodes.clear();
        self.cut_authored_cameras();
        self.invalidate_convergence();
        true
    }

    /// The component values `nodes` hold, or `None` when one is not to be
    /// written in place.
    fn component_edits(&self, nodes: &[NodeData]) -> Option<ComponentEdits> {
        let edited: Vec<NodeData> = nodes
            .iter()
            .cloned()
            .map(|mut node| {
                node.components.remove(DISABLED_COMPONENT_KEY);
                node
            })
            .filter(|node| !node.components.is_empty())
            .collect();
        if edited.is_empty() {
            return Some(ComponentEdits::default());
        }
        if edited.iter().any(|node| node.instance.is_some()) {
            return None;
        }
        let world = &self.app.world;
        let registry = world.get_resource::<NodeComponentRegistry>()?;
        let policy = world.get_resource::<NodeLoadPolicy>();
        let named: usize = edited.iter().map(|node| node.components.len()).sum();
        let file = NodeFile {
            header: NodeHeader {
                id: uuid::Uuid::nil(),
                name: String::new(),
                format_version: NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes: edited,
        };
        let (canonical, _) = canonicalize_node_file(&file, &registry, false);
        let mut edits = Vec::with_capacity(named);
        for node in &canonical.nodes {
            let entity = world.lookup_by_id(node.id)?;
            for (key, value) in &node.components {
                if policy.as_ref().is_some_and(|policy| policy.leaves_out_component(key)) {
                    return None;
                }
                let payload = try_decode_component_payload(key, value).ok()?;
                let descriptor = registry.get_by_descriptor_id(payload.descriptor_id)?;
                let enableable = world.component_is_enableable(descriptor.type_id);
                if !self.edits_in_place(descriptor.component_descriptor.key.as_str())
                    || !world.has_component_by_id(entity, descriptor.type_id)
                    || !enableable && names_enablement(value)
                {
                    return None;
                }
                let fields = decode_component_fields(&descriptor.component_descriptor, &payload.fields).ok()?;
                edits.push(ComponentEdit {
                    entity,
                    type_id: descriptor.type_id,
                    deserialize: descriptor.deserialize_fn.clone(),
                    fields: Value::Table(fields),
                    enabled: payload.enabled,
                });
            }
        }
        // A load leaves out, with a warning, what has no canonical form.
        if edits.len() != named {
            return None;
        }
        let name_assets = !collect_node_asset_references(&registry, &canonical).ok()?.is_empty();
        Some(ComponentEdits { edits, name_assets })
    }

    fn edits_in_place(&self, component: &str) -> bool {
        component == WORLD_TEXT
            || self
                .extensions
                .iter()
                .any(|extension| extension.components_edited_in_place().contains(&component))
    }

    /// Whether turning `entity` on or off reaches only components the view
    /// edits in place, on it and on every node below it.
    fn turns_in_place(&self, entity: Entity) -> bool {
        let world = &self.app.world;
        let Some(registry) = world.get_resource::<NodeComponentRegistry>() else {
            return false;
        };
        let of_every_node = [
            ComponentTypeId::of::<Disabled>(),
            ComponentTypeId::of::<Name>(),
            ComponentTypeId::of::<Transform2D>(),
            ComponentTypeId::of::<Transform3D>(),
            ComponentTypeId::of::<WorldTransform2D>(),
            ComponentTypeId::of::<WorldTransform3D>(),
        ];
        let other: Vec<ComponentTypeId> = registry
            .descriptors()
            .filter(|descriptor| {
                !of_every_node.contains(&descriptor.type_id)
                    && !self.edits_in_place(descriptor.component_descriptor.key.as_str())
            })
            .map(|descriptor| descriptor.type_id)
            .collect();
        world
            .collect_descendants(entity)
            .into_iter()
            .chain([entity])
            .all(|entity| !other.iter().any(|type_id| world.has_component_by_id(entity, *type_id)))
    }

    fn node_move(&self, node: &NodeData) -> Option<Move> {
        let world = &self.app.world;
        let entity = world.lookup_by_id(node.id)?;
        if !self.entity_to_node.contains_key(&entity) {
            return None;
        }
        let shown_name = world.get_component::<Name>(entity);
        let name = if shown_name.as_ref().map_or("", |name| name.as_str()) == &*node.name {
            None
        } else if node.instance.is_some() || node.name.is_empty() || acacia_node::name::validate(&node.name).is_err() {
            return None;
        } else {
            Some(Name::new(node.name.to_string()))
        };
        let active = !node.components.contains_key(DISABLED_COMPONENT_KEY);
        let active = (active != world.get_component::<Disabled>(entity).is_none()).then_some(active);
        if active.is_some() && (node.instance.is_some() || !self.turns_in_place(entity)) {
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
            name,
            active,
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

/// Whether a component's stored table sets its enable bit.
pub(super) fn names_enablement(value: &Value) -> bool {
    value
        .as_table()
        .and_then(|table| table.get(COMPONENT_METADATA_TABLE))
        .and_then(Value::as_table)
        .is_some_and(|metadata| metadata.contains_key(COMPONENT_ENABLED_FIELD))
}
