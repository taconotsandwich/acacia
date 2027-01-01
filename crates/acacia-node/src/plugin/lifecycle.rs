use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

#[cfg(feature = "std")]
use acacia_core::__private::collections::HashSet;

use acacia_api_desc as desc;
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(feature = "std")]
use acacia_loader::{AssetServer, GroupHandle};
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{COMPONENT_FIELDS_FIELD, NodeFile, try_decode_component_payload};
use crate::load::validation::NodeLoadResult;
use crate::operation::NodeLoadOpState;
#[cfg(feature = "std")]
use crate::operation::NodeLoadOperation;
use crate::plugin::registry::{LoadedNode, LoadedNodeOwner, LoadedNodeRegistry};
use crate::registry::NodeComponentRegistry;

/// System that ticks all active node load operations each frame, advancing state
/// based on asset loading progress. Runs in `Phase::EarlyUpdate`.
pub(super) fn node_load_operation_tick_system(world: &mut World) {
    let operations = world.resource::<LoadedNodeRegistry>().operations().to_vec();
    for op in operations {
        #[cfg(feature = "std")]
        op.tick_in_world(world);
        #[cfg(not(feature = "std"))]
        op.tick();
    }
}

/// Exclusive system that processes pending unloads, unloads every file left
/// with no root, and processes queued node loads additively. Runs in
/// `Phase::PostRender`.
pub(super) fn loaded_node_system(world: &mut World) {
    let mut manager = match world.remove_resource::<LoadedNodeRegistry>() {
        Some(q) => q,
        None => return,
    };

    // 1. Unload the requested files and every file left with no root, however
    // its roots died or moved into another file. An unload despawns each
    // entity the file owns with its whole subtree, so whatever hangs under the
    // file's nodes goes with them, whatever owner it carries; the files are
    // checked again after it, so a file whose last root went with it unloads
    // too and the unloads chain.
    let mut unloads = core::mem::take(&mut manager.pending_unloads);
    queue_rootless_files(world, &mut manager, &mut unloads);
    let mut next = 0;
    while let Some(&node_id) = unloads.get(next) {
        next += 1;
        let owned: Vec<Entity> = world
            .entities()
            .filter(|&entity| {
                world
                    .get_component::<LoadedNodeOwner>(entity)
                    .is_some_and(|owner| owner.0 == node_id)
            })
            .collect();

        for entity in owned {
            world.despawn_recursive(entity);
        }

        manager.loaded_nodes.remove(&node_id);
        queue_rootless_files(world, &mut manager, &mut unloads);
    }
    world.insert_resource(manager);

    process_queued_operations(world);

    // 3. Clean up completed/cancelled/failed operations.
    world
        .resource_mut::<LoadedNodeRegistry>()
        .operations
        .retain(|op| matches!(op.state(), NodeLoadOpState::Loading | NodeLoadOpState::Ready));
}

/// Drop every root a loaded file no longer has, dead or owned by another file
/// or by none after a move, and queue each file left with no root for
/// unloading unless it already is. A load registers a file only once its roots
/// exist, so an entry with none left is one whose roots died or moved away.
fn queue_rootless_files(world: &World, manager: &mut LoadedNodeRegistry, unloads: &mut Vec<Uuid>) {
    for loaded in manager.loaded_nodes.values_mut() {
        let node_id = loaded.node_id;
        loaded.root_entities.retain(|&root| {
            world
                .get_component::<LoadedNodeOwner>(root)
                .is_some_and(|owner| owner.0 == node_id)
        });
        if loaded.root_entities.is_empty() && !unloads.contains(&node_id) {
            unloads.push(node_id);
        }
    }
}

/// Hand `child`, just placed under a new parent, and its whole subtree the
/// parent's loaded-file owner, or take theirs away when the parent has none,
/// as moving a node under another scene's node moves it into that scene.
/// `World::set_parent` runs it through the world's `NodeGuardHooks`, so every
/// reparent applies it: hierarchy calls and commands, script APIs, and an
/// instantiation or clone placed under a parent. A node moved to the root
/// keeps its owner.
pub(super) fn take_parent_owner(world: &mut World, child: Entity) {
    let Some(parent) = world.get_component::<Parent>(child).map(|parent| parent.0) else {
        return;
    };
    let owner = world.get_component::<LoadedNodeOwner>(parent).map(|owner| *owner);
    let mut pending = vec![child];
    while let Some(entity) = pending.pop() {
        let current = world.get_component::<LoadedNodeOwner>(entity).map(|owner| *owner);
        if current != owner {
            match owner {
                Some(owner) => world.add_component(entity, owner),
                None => {
                    world.remove_component::<LoadedNodeOwner>(entity);
                }
            }
        }
        if let Some(children) = world.get_component::<Children>(entity) {
            pending.extend(children.0.iter().copied());
        }
    }
}

/// Load `node_file` into `world` as a loaded file the world's
/// [`LoadedNodeRegistry`] records under `path`: every entity the load spawns
/// carries the file's [`LoadedNodeOwner`] and its roots become the entry's
/// roots, so [`unload_node`] and the loaded-node system unload it. The
/// player's startup node, Play, scripts, asynchronous loads and the console
/// load through it. `path` names the file the bytes came from, or is empty
/// for a world handed over in memory.
///
/// A world without a [`LoadedNodeRegistry`] fails with
/// [`NodeError::LoadedNodeRegistryMissing`], and a file already loaded with
/// [`NodeError::DuplicateNodeId`]; neither spawns anything.
pub fn load_registered_node_file(
    world: &mut World,
    path: &str,
    node_file: &NodeFile,
) -> Result<NodeLoadResult, NodeError> {
    let node_id = node_file.header.id;
    let already_loaded = world
        .get_resource::<LoadedNodeRegistry>()
        .ok_or(NodeError::LoadedNodeRegistryMissing)?
        .is_loaded(node_id);
    if already_loaded {
        return Err(NodeError::DuplicateNodeId(node_id));
    }

    let load = super::world_io::load_node_file_into_world(world, node_file)?;
    world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");
    for &entity in &load.all_entities {
        world.add_component(entity, LoadedNodeOwner(load.node_id));
    }
    world.resource_mut::<LoadedNodeRegistry>().register_node(LoadedNode {
        node_id: load.node_id,
        name: load.node_name.clone(),
        path: path.to_string(),
        root_entities: load.root_entities.clone(),
    });
    Ok(load)
}

#[cfg(feature = "std")]
fn process_queued_operations(world: &mut World) {
    // Process ALL queued operations additively (not last-one-wins).
    let queued: Vec<NodeLoadOperation> = world
        .resource::<LoadedNodeRegistry>()
        .operations
        .iter()
        .filter(|op| op.state() == NodeLoadOpState::Queued)
        .cloned()
        .collect();

    for op in queued {
        let node_path = op.node_path().to_string();
        let result = current_node_file(&node_path, op.take_decoded_file())
            .and_then(|node_file| load_registered_node_file(world, &node_path, &node_file));
        match result {
            Ok(load) => {
                op.set_node_id(load.node_id);
                op.mark_complete();
            }
            Err(_) => op.mark_failed(),
        }
    }
}

#[cfg(not(feature = "std"))]
fn process_queued_operations(_world: &mut World) {}

/// A node file as decoded from `bytes`.
#[cfg(feature = "std")]
pub(crate) struct DecodedFile {
    bytes: Vec<u8>,
    node_file: NodeFile,
}

/// The node file at `path` as it is on disk now: `decoded` when the file still
/// holds the bytes that was decoded from.
#[cfg(feature = "std")]
fn current_node_file(path: &str, decoded: Option<DecodedFile>) -> Result<NodeFile, NodeError> {
    let bytes = std::fs::read(path)?;
    match decoded {
        Some(decoded) if decoded.bytes == bytes => Ok(decoded.node_file),
        _ => crate::binary::read::read_binary(&bytes),
    }
}

/// One asset id a node file references, with the authoring location that
/// spelled it.
///
/// The runtime only needs the ids (it preloads them); the build tool needs to
/// name the offending field back to whoever authored it, so both go through the
/// same walk and the runtime discards what it does not use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeAssetReference {
    /// The authored node name that carries the component.
    pub node: String,
    /// The component's schema name (e.g. `SpriteRenderer`).
    pub component: String,
    /// The dotted authored field path (e.g. `Sprite`), or `None` when the
    /// component supplies its own dependency collector and no single field owns
    /// the id.
    pub field: Option<String>,
    /// The referenced asset id. Never [`AssetId::NIL`].
    pub id: AssetId,
}

impl NodeAssetReference {
    /// `Node.Component.Field`, or `Node.Component` when no field owns the id.
    pub fn location(&self) -> String {
        match &self.field {
            Some(field) => format!("{}.{}.{}", self.node, self.component, field),
            None => format!("{}.{}", self.node, self.component),
        }
    }
}

/// Every asset reference in `node_file`, in node then component then field
/// order, with duplicates preserved so each authoring site is reported.
///
/// Components must already be in descriptor-id storage form (see
/// [`canonicalize_node_components`](crate::canonicalize::canonicalize_node_components)).
/// An unknown component or an unreadable reference field is an error here,
/// because the load that follows would fail on it too. Unset references - an
/// empty string or [`AssetId::NIL`] - are not references and never appear.
pub fn collect_node_asset_references(
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
) -> Result<Vec<NodeAssetReference>, NodeError> {
    collect_references(registry, node_file, WalkPolicy::Strict)
}

/// Every asset reference `registry` can read out of `node_file`, skipping
/// components it does not know and reference fields it cannot read an id from.
///
/// This is the view a tool wants when it checks referenced ids against a
/// catalog. Its registry is not the player's - a build tool assembles one from
/// the engine packages alone, while a player's also carries whatever its native
/// plugins register - so an unreadable component is not evidence of a broken
/// node, and neither is a reference field holding something other than an id.
/// Both are separate defects, for whoever owns that data to report.
pub fn collect_resolvable_node_asset_references(
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
) -> Result<Vec<NodeAssetReference>, NodeError> {
    collect_references(registry, node_file, WalkPolicy::SkipUnreadable)
}

/// Appends every asset id a value without a schema names: each string, at any
/// depth of its arrays and tables, that parses as an asset id other than
/// [`AssetId::NIL`], in walk order with duplicates kept.
///
/// Such a value cannot tell a reference from a string that only looks like an
/// id, so a caller keeps the ids its own catalog knows.
pub fn collect_value_asset_ids(value: &acacia_binary::Value, ids: &mut Vec<AssetId>) {
    match value {
        acacia_binary::Value::String(text) => {
            if let Ok(id) = text.parse::<AssetId>()
                && id != AssetId::NIL
            {
                ids.push(id);
            }
        }
        acacia_binary::Value::Array(items) => {
            for item in items {
                collect_value_asset_ids(item, ids);
            }
        }
        acacia_binary::Value::Table(table) => {
            for item in table.values() {
                collect_value_asset_ids(item, ids);
            }
        }
        _ => {}
    }
}

#[cfg(feature = "std")]
pub(super) fn collect_node_asset_refs(
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
) -> Result<Vec<AssetId>, NodeError> {
    let mut seen = HashSet::new();
    Ok(collect_node_asset_references(registry, node_file)?
        .into_iter()
        .filter(|reference| seen.insert(reference.id))
        .map(|reference| reference.id)
        .collect())
}

/// What a walk does with data this registry cannot read: an unknown descriptor
/// id, or a reference field holding something that is not an asset id.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WalkPolicy {
    Strict,
    SkipUnreadable,
}

/// The node and component a walked field belongs to, threaded through the
/// recursion so every collected id can name its authoring site.
struct NodeAssetSite<'a> {
    node: &'a str,
    component: &'a str,
}

fn collect_references(
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
    policy: WalkPolicy,
) -> Result<Vec<NodeAssetReference>, NodeError> {
    let mut refs = Vec::new();

    for node in &node_file.nodes {
        for (component_key, value) in &node.components {
            let payload = try_decode_component_payload(component_key, value).map_err(|error| {
                NodeError::ComponentDeserialize {
                    component: component_key.clone(),
                    message: error.to_string(),
                }
            })?;
            let descriptor = match registry.get_by_descriptor_id(payload.descriptor_id) {
                Some(descriptor) => descriptor,
                None if policy == WalkPolicy::SkipUnreadable => continue,
                None => {
                    return Err(registry
                        .group_by_descriptor_id(payload.descriptor_id)
                        .and_then(|group| registry.group_error(group))
                        .unwrap_or_else(|| NodeError::UnknownComponent(payload.descriptor_id.to_string())));
                }
            };
            let component = descriptor.component_descriptor.name.clone();
            if let Some(collector) = &descriptor.asset_dependency_fn {
                for id in collector(&payload.fields)? {
                    if id != AssetId::NIL {
                        refs.push(NodeAssetReference {
                            node: node.name.to_string(),
                            component: component.clone(),
                            field: None,
                            id,
                        });
                    }
                }
                continue;
            }
            let stable_fields = payload
                .fields
                .as_table()
                .ok_or_else(|| NodeError::ComponentDeserialize {
                    component: descriptor.name.to_string(),
                    message: format!("{COMPONENT_FIELDS_FIELD} must be a table"),
                })?;
            collect_asset_refs_from_fields(
                &descriptor.component_descriptor.key,
                &descriptor.component_descriptor.fields,
                Vec::new(),
                stable_fields,
                &NodeAssetSite {
                    node: &node.name,
                    component: &component,
                },
                policy,
                &mut refs,
            )?;
        }
    }

    Ok(refs)
}

fn collect_asset_refs_from_fields(
    component_key: &desc::DescriptorKey,
    fields: &[desc::FieldDescriptor],
    prefix: Vec<String>,
    stable_fields: &acacia_binary::Table,
    site: &NodeAssetSite<'_>,
    policy: WalkPolicy,
    refs: &mut Vec<NodeAssetReference>,
) -> Result<(), NodeError> {
    for field in fields {
        if !field.visibility.serializable {
            continue;
        }
        let mut path = prefix.clone();
        path.push(field.name.clone());
        if let desc::FieldType::Table { fields } = &field.ty {
            collect_asset_refs_from_fields(component_key, fields, path, stable_fields, site, policy, refs)?;
            continue;
        }
        let field_path = path.join(".");
        let field_id = desc::FieldId::from_component_field(component_key, &field_path);
        if let Some(value) = stable_fields.get(&field_id.to_string()) {
            // A field this walk cannot read is a defect in its own right, and
            // one a lenient caller has not been asked to report. Keep whatever
            // the field yielded before the stop and move to the next one.
            match collect_asset_refs_from_value(&field.ty, value, site, &field_path, refs) {
                Ok(()) => {}
                Err(_) if policy == WalkPolicy::SkipUnreadable => continue,
                Err(message) => {
                    return Err(NodeError::ComponentDeserialize {
                        component: component_key.to_string(),
                        message,
                    });
                }
            }
        }
    }
    Ok(())
}

fn collect_asset_refs_from_value(
    field_type: &desc::FieldType,
    value: &acacia_binary::Value,
    site: &NodeAssetSite<'_>,
    field_path: &str,
    refs: &mut Vec<NodeAssetReference>,
) -> Result<(), String> {
    match field_type {
        desc::FieldType::AssetRef { .. } => {
            if crate::node_component::asset_reference_is_none(value) {
                return Ok(());
            }
            let Some(text) = value.as_str() else {
                return Err("asset reference field must be an asset id string".to_string());
            };
            if text.is_empty() {
                return Ok(());
            }
            let id = text
                .parse::<AssetId>()
                .map_err(|error| format!("asset reference must be a valid asset id: {error}"))?;
            if id != AssetId::NIL {
                refs.push(NodeAssetReference {
                    node: site.node.to_string(),
                    component: site.component.to_string(),
                    field: Some(field_path.to_string()),
                    id,
                });
            }
            Ok(())
        }
        desc::FieldType::Array { element } => {
            let Some(items) = value.as_array() else {
                return Err("asset reference array field must be an array".to_string());
            };
            for (index, item) in items.iter().enumerate() {
                collect_asset_refs_from_value(element, item, site, &format!("{field_path}[{index}]"), refs)?;
            }
            Ok(())
        }
        desc::FieldType::Table { fields } => {
            let Some(table) = value.as_table() else {
                return Err("asset reference table field must be a table".to_string());
            };
            for field in fields {
                if let Some(child) = table.get(&field.name) {
                    collect_asset_refs_from_value(
                        &field.ty,
                        child,
                        site,
                        &format!("{field_path}.{}", field.name),
                        refs,
                    )?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(feature = "std")]
fn node_dependency_group(
    world: &mut World,
    node_path: &str,
) -> Result<(GroupHandle, super::readiness::SceneAssets, DecodedFile), NodeError> {
    let bytes = std::fs::read(node_path)?;
    let node_file = crate::binary::read::read_binary(&bytes)?;
    let (asset_refs, assets) = {
        let registry = world.resource::<NodeComponentRegistry>();
        super::readiness::SceneAssets::with_references(world, &registry, &node_file)?
    };

    let server = world.resource_mut::<AssetServer>();
    let mut handles = Vec::with_capacity(asset_refs.len());
    for id in asset_refs {
        match server.load_by_id_untyped(id) {
            Ok(handle) => handles.push((id, handle)),
            Err(_) => {
                if let Some(handle) = server.get_untyped_handle(id) {
                    handles.push((id, handle));
                }
            }
        }
    }
    Ok((GroupHandle::new(handles), assets, DecodedFile { bytes, node_file }))
}

/// Start an async node load. Returns a `NodeLoadOperation` that tracks progress.
///
/// The node's assets are loaded in the background. Once ready, call
/// `op.allow_activation()` to queue node activation for end-of-frame.
#[cfg(feature = "std")]
pub fn load_node_async(world: &mut World, node_path: &str) -> NodeLoadOperation {
    let (group, prepared) = match node_dependency_group(world, node_path) {
        Ok((group, assets, decoded)) => (group, Some((assets, decoded))),
        Err(error) => {
            tracing::error!("node file '{node_path}' cannot be loaded: {error}");
            (GroupHandle::new(vec![]), None)
        }
    };
    let op = NodeLoadOperation::new(group, node_path.to_string());
    match prepared {
        Some((assets, decoded)) => {
            op.set_scene_assets(assets);
            op.set_decoded_file(decoded);
        }
        None => op.mark_failed(),
    }

    let mut manager = world.resource_mut::<LoadedNodeRegistry>();
    manager.push_operation(op.clone());

    op
}

/// Request unloading a loaded node by ID.
/// The actual despawn happens at end-of-frame in the loaded-node system.
pub fn unload_node(world: &mut World, node_id: Uuid) -> bool {
    let mut manager = world.resource_mut::<LoadedNodeRegistry>();
    manager.request_unload(node_id)
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/plugin/async_file_changes.rs"]
mod async_file_change_tests;
