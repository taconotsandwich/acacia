use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_asset::{
    project_import_cache_dir, resolve_node_instance_source, AssetRegistry, NodeInstanceAsset,
};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{LocalTransform2D, LocalTransform3D, World};
use acacia_editor_play::{PlayError, PlayLog, PlayLogLevel};
use acacia_node::file::{
    component_storage_key, decode_component_fields, encode_component_payload,
    try_decode_component_payload,
};
use acacia_node::{
    expand_all_instances, expand_all_instances_with_field_map, materialize_node_reference_table,
    script_fields_without_metadata, script_table_enabled, DeserializeFn, NodeComponentDescriptor,
    NodeComponentRegistry, NodeData, NodeError, NodeFile, NodeInstanceResolver, SerializeFn,
};
use acacia_scripting::field_map::{
    dynamic_toml_to_binary, validate_dynamic_field_payload, FieldMapResource,
};
use acacia_scripting_core::field_map::{
    canonicalize_authored_script_table, try_apply_toml_to_blob,
};
use acacia_scripting_core::{
    FfiBool, FfiEntity, FfiScriptTypeId, ManagedScriptStore, PendingScriptFields,
    ScriptReferenceTable, ScriptTypeId, ScriptTypeMap, StatusCode,
};
use glam::{Quat, Vec2, Vec3};

struct PreparedLiveScript {
    canonical_name: String,
    type_id: ScriptTypeId,
    fixed_fields: Vec<u8>,
    dynamic_fields: Vec<(String, Vec<u8>)>,
    authored_toml: Vec<u8>,
    enabled: bool,
}

#[derive(Clone, Copy)]
struct CurrentLiveScript {
    type_id: ScriptTypeId,
    gc_handle: u64,
    attachment_identity: u64,
    enabled: bool,
    fixed_len: usize,
}

struct PreparedScriptApplication {
    desired: Vec<PreparedLiveScript>,
    current: Vec<CurrentLiveScript>,
    references: Option<ScriptReferenceTable>,
    had_reference_table: bool,
    had_pending_scripts: bool,
}

struct PreparedLiveComponentUpdate {
    name: String,
    type_id: ComponentTypeId,
    serialize: SerializeFn,
    deserialize: DeserializeFn,
    value: toml::Value,
}

struct LiveComponentSnapshot {
    name: String,
    type_id: ComponentTypeId,
    deserialize: DeserializeFn,
    value: Option<toml::Value>,
}

struct LiveNodeRollback {
    active: bool,
    transform_3d: Option<LocalTransform3D>,
    transform_2d: Option<LocalTransform2D>,
    restore_transform_3d: bool,
    restore_transform_2d: bool,
    components: Vec<LiveComponentSnapshot>,
}

impl LiveNodeRollback {
    fn capture(
        world: &World,
        entity: Entity,
        node: &NodeData,
        updates: &[PreparedLiveComponentUpdate],
    ) -> Result<Self, PlayError> {
        let mut captured_types = HashSet::new();
        let mut components = Vec::new();
        for update in updates {
            if !captured_types.insert(update.type_id) {
                continue;
            }
            let value = if world.has_component_by_id(entity, update.type_id) {
                Some((update.serialize)(world, entity).ok_or_else(|| {
                    PlayError::backend(format!(
                        "failed to snapshot live component '{}' before applying changes",
                        update.name
                    ))
                })?)
            } else {
                None
            };
            components.push(LiveComponentSnapshot {
                name: update.name.clone(),
                type_id: update.type_id,
                deserialize: update.deserialize.clone(),
                value,
            });
        }
        Ok(Self {
            active: world
                .get_component::<acacia_ecs::Disabled>(entity)
                .is_none(),
            transform_3d: world.get_component::<LocalTransform3D>(entity).copied(),
            transform_2d: world.get_component::<LocalTransform2D>(entity).copied(),
            restore_transform_3d: node.transform_3d.is_some(),
            restore_transform_2d: node.transform_2d.is_some(),
            components,
        })
    }

    fn restore(self, world: &mut World, entity: Entity) -> Vec<String> {
        let mut errors = Vec::new();
        for snapshot in self.components.into_iter().rev() {
            match snapshot.value {
                Some(value) => {
                    if let Err(error) = (snapshot.deserialize)(world, entity, &value) {
                        errors.push(format!(
                            "failed to restore component '{}': {error}",
                            snapshot.name
                        ));
                    }
                }
                None => {
                    if let Err(error) = world.remove_component_by_id(entity, snapshot.type_id) {
                        errors.push(format!(
                            "failed to remove newly added component '{}': {error}",
                            snapshot.name
                        ));
                    }
                }
            }
        }
        if self.restore_transform_3d {
            match self.transform_3d {
                Some(transform) => world.add_component(entity, transform),
                None => {
                    world.remove_component::<LocalTransform3D>(entity);
                }
            }
        }
        if self.restore_transform_2d {
            match self.transform_2d {
                Some(transform) => world.add_component(entity, transform),
                None => {
                    world.remove_component::<LocalTransform2D>(entity);
                }
            }
        }
        world.set_active(entity, self.active);
        world.propagate_active_hierarchy();
        world.propagate_transforms_3d();
        world.propagate_transforms_2d();
        errors
    }
}

pub(super) fn apply_to_live_world(world: &mut World, node: &NodeData) -> Result<(), PlayError> {
    let entity = world
        .lookup_by_id(node.id)
        .ok_or_else(|| PlayError::backend(format!("node '{}' is not loaded in play", node.id)))?;

    if node.components.contains_key("Disabled") {
        return Err(PlayError::backend(
            "component 'Disabled' is not canonical; use 'acacia.core.Disabled'",
        ));
    }

    let (updates, script_application) = {
        let registry = world
            .get_resource::<NodeComponentRegistry>()
            .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
        let mut updates = Vec::new();
        for (name, value) in &node.components {
            if name == "acacia.core.Disabled" {
                continue;
            }
            if let Some((descriptor, value)) = live_component_update(registry, name, value)? {
                updates.push(PreparedLiveComponentUpdate {
                    name: descriptor.name.to_string(),
                    type_id: descriptor.type_id,
                    serialize: descriptor.serialize_fn.clone(),
                    deserialize: descriptor.deserialize_fn.clone(),
                    value,
                });
            }
        }
        let script_application = prepare_script_application(world, entity, node, registry)?;
        (updates, script_application)
    };
    let rollback = LiveNodeRollback::capture(world, entity, node, &updates)?;

    let active = !node.components.contains_key("acacia.core.Disabled");
    world.set_active(entity, active);

    if let Some(transform) = &node.transform_3d {
        world.add_component(
            entity,
            LocalTransform3D {
                position: Vec3::from_array(transform.position),
                rotation: Quat::from_array(transform.rotation).normalize(),
                scale: Vec3::from_array(transform.scale),
            },
        );
    }
    if let Some(transform) = &node.transform_2d {
        world.add_component(
            entity,
            LocalTransform2D {
                position: Vec2::from_array(transform.position),
                rotation: transform.rotation,
                scale: Vec2::from_array(transform.scale),
            },
        );
    }

    for update in updates {
        if let Err(error) = (update.deserialize)(world, entity, &update.value) {
            let error = PlayError::backend(format!("failed to apply {}: {error}", update.name));
            return Err(rollback_live_node_error(
                world, entity, rollback, error, false,
            ));
        }
    }

    if let Err(error) = apply_script_application(world, entity, script_application) {
        return Err(rollback_live_node_error(
            world, entity, rollback, error, true,
        ));
    }

    world.propagate_active_hierarchy();
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();
    Ok(())
}

fn rollback_live_node_error(
    world: &mut World,
    entity: Entity,
    rollback: LiveNodeRollback,
    error: PlayError,
    script_application_failed: bool,
) -> PlayError {
    let mut message = error.to_string();
    let rollback_errors = rollback.restore(world, entity);
    if script_application_failed {
        match acacia_runtime::abort_managed_play(world) {
            Ok(true) => message.push_str(
                "; reversible node state was restored and managed play was terminated because script effects could not be safely replayed",
            ),
            Ok(false) => message.push_str(
                "; reversible node state was restored, but managed script effects could not be replayed because no hosted managed play session was loaded",
            ),
            Err(error) => message.push_str(&format!(
                "; reversible node state was restored, but terminating managed play also failed: {error}"
            )),
        }
    }
    if !rollback_errors.is_empty() {
        message.push_str("; rollback was incomplete: ");
        message.push_str(&rollback_errors.join("; "));
    }
    PlayError::backend(message)
}

fn prepare_script_application(
    world: &World,
    entity: Entity,
    node: &NodeData,
    registry: &NodeComponentRegistry,
) -> Result<PreparedScriptApplication, PlayError> {
    let current = world
        .get_resource::<ManagedScriptStore>()
        .map(|store| {
            store
                .scripts_for_entity(entity)
                .map(|(type_id, entry)| CurrentLiveScript {
                    type_id,
                    gc_handle: entry.slot().gc_handle,
                    attachment_identity: entry.attachment_identity(),
                    enabled: entry.slot().is_enabled(),
                    fixed_len: entry.fixed_fields().len(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let had_reference_table = world
        .get_component::<ScriptReferenceTable>(entity)
        .is_some();
    let had_pending_scripts = world.get_component::<PendingScriptFields>(entity).is_some();
    let needs_field_map = !node.scripts.is_empty()
        || !node.refs.is_empty()
        || !current.is_empty()
        || had_reference_table
        || had_pending_scripts;
    let field_map = world.get_resource::<FieldMapResource>();
    if needs_field_map && field_map.is_none() {
        return Err(PlayError::backend(
            "managed script live apply requires the authoritative field map",
        ));
    }

    let desired = match field_map {
        Some(field_map) => prepare_desired_scripts(world, node, field_map)?,
        None => Vec::new(),
    };
    let desired_by_type = desired
        .iter()
        .map(|script| (script.type_id, script))
        .collect::<HashMap<_, _>>();
    let script_types = world.get_resource::<ScriptTypeMap>();
    for existing in &current {
        if existing.gc_handle != 0
            && desired_by_type.contains_key(&existing.type_id)
            && !script_types.is_some_and(|types| types.is_registered(existing.type_id))
        {
            return Err(PlayError::backend(format!(
                "live script type {:#018x} is no longer registered",
                existing.type_id.0
            )));
        }
        if let Some(desired) = desired_by_type.get(&existing.type_id) {
            if existing.fixed_len != desired.fixed_fields.len() {
                return Err(PlayError::backend(format!(
                    "live script '{}' fixed storage has {} bytes; its authoritative layout requires {}",
                    desired.canonical_name,
                    existing.fixed_len,
                    desired.fixed_fields.len()
                )));
            }
            if existing.gc_handle != 0 && existing.attachment_identity == 0 {
                return Err(PlayError::backend(format!(
                    "live script '{}' has no attachment identity",
                    desired.canonical_name
                )));
            }
        }
    }

    let references = match field_map {
        Some(field_map) => materialize_node_reference_table(node, field_map, registry)
            .map_err(|error| PlayError::backend(format!("invalid script references: {error}")))?,
        None => None,
    };
    if let Some(table) = world.get_component::<ScriptReferenceTable>(entity) {
        let retirements = table
            .iter()
            .filter(|(_, entry)| entry.gc_handle().0 != 0)
            .count();
        if retirements != 0
            && !acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback(world)
        {
            return Err(PlayError::backend(
                "live script references cannot be replaced without a managed retirement dispatcher",
            ));
        }
    }

    Ok(PreparedScriptApplication {
        desired,
        current,
        references,
        had_reference_table,
        had_pending_scripts,
    })
}

fn prepare_desired_scripts(
    world: &World,
    node: &NodeData,
    field_map: &FieldMapResource,
) -> Result<Vec<PreparedLiveScript>, PlayError> {
    if node.scripts.is_empty() {
        return Ok(Vec::new());
    }
    let script_types = world.get_resource::<ScriptTypeMap>().ok_or_else(|| {
        PlayError::backend("managed script live apply requires the script type registry")
    })?;
    let mut canonical_names = HashSet::new();
    let mut type_ids = HashSet::new();
    let mut desired = Vec::with_capacity(node.scripts.len());
    for (authored_name, value) in &node.scripts {
        let script_table = value.as_table().ok_or_else(|| {
            PlayError::backend(format!(
                "script '{authored_name}' must be represented by a TOML table"
            ))
        })?;
        let canonical_name = field_map
            .canonical_name_for_authored(authored_name)
            .ok_or_else(|| {
                PlayError::backend(format!(
                    "script '{authored_name}' has no authoritative field-map registration"
                ))
            })?
            .to_owned();
        if !canonical_names.insert(canonical_name.clone()) {
            return Err(PlayError::backend(format!(
                "script '{canonical_name}' appears more than once through canonical or historical names"
            )));
        }
        let entry = field_map.get_by_name(&canonical_name).ok_or_else(|| {
            PlayError::backend(format!(
                "script '{canonical_name}' has no authoritative field-map layout"
            ))
        })?;
        let type_id = ScriptTypeId(entry.type_id);
        if !type_ids.insert(type_id) {
            return Err(PlayError::backend(format!(
                "multiple script names resolve to type {:#018x}",
                type_id.0
            )));
        }
        let info = script_types.get(type_id).ok_or_else(|| {
            PlayError::backend(format!("script '{canonical_name}' is not registered"))
        })?;
        let packet_layout = field_map
            .script_packet_layout_id(type_id.0)
            .map_err(|error| {
                PlayError::backend(format!(
                    "script '{canonical_name}' has invalid packet metadata: {error}"
                ))
            })?;
        let layout_matches = info.name == canonical_name
            && packet_layout == info.layout_fingerprint
            && entry.layout_fingerprint == info.layout_fingerprint
            && entry.blob_size as usize == info.user_field_size
            && entry.blob_alignment as usize == info.field_blob_alignment
            && entry.default_blob.len() == info.field_blob_size;
        if !layout_matches {
            return Err(PlayError::backend(format!(
                "script '{canonical_name}' runtime storage does not match its authoritative field-map layout"
            )));
        }

        let canonical =
            canonicalize_authored_script_table(script_table, entry).map_err(|error| {
                PlayError::backend(format!(
                    "ambiguous script field aliases for '{canonical_name}': {error}"
                ))
            })?;
        let enabled = script_table_enabled(&canonical);
        let fields = script_fields_without_metadata(&canonical);
        let mut fixed_fields = entry.default_blob.clone();
        try_apply_toml_to_blob(&fields, &entry.fields, &mut fixed_fields).map_err(|error| {
            PlayError::backend(format!(
                "failed to encode fixed script fields for '{canonical_name}': {error}"
            ))
        })?;

        let mut defaults = HashMap::new();
        for default in &entry.dynamic_defaults {
            let dynamic = entry
                .dynamic_fields
                .iter()
                .find(|dynamic| dynamic.name == default.name)
                .ok_or_else(|| {
                    PlayError::backend(format!(
                        "script '{canonical_name}' has a dynamic default without a declared field: '{}'",
                        default.name
                    ))
                })?;
            if !validate_dynamic_field_payload(&default.bytes, dynamic) {
                return Err(PlayError::backend(format!(
                    "script '{canonical_name}' dynamic default '{}' violates its authoritative layout",
                    default.name
                )));
            }
            if defaults
                .insert(default.name.as_str(), default.bytes.as_slice())
                .is_some()
            {
                return Err(PlayError::backend(format!(
                    "script '{canonical_name}' declares dynamic default '{}' more than once",
                    default.name
                )));
            }
        }
        let mut dynamic_fields = Vec::new();
        for dynamic in &entry.dynamic_fields {
            let bytes = match fields.get(&dynamic.name) {
                Some(value) => dynamic_toml_to_binary(value, dynamic).ok_or_else(|| {
                    PlayError::backend(format!(
                        "failed to encode dynamic script field '{}.{}'",
                        canonical_name, dynamic.name
                    ))
                })?,
                None => match defaults.get(dynamic.name.as_str()) {
                    Some(bytes) => bytes.to_vec(),
                    None => continue,
                },
            };
            dynamic_fields.push((dynamic.name.clone(), bytes));
        }
        let authored_toml = toml::to_string(&fields)
            .map_err(|error| {
                PlayError::backend(format!(
                    "failed to serialize script fields for '{canonical_name}': {error}"
                ))
            })?
            .into_bytes();
        desired.push(PreparedLiveScript {
            canonical_name,
            type_id,
            fixed_fields,
            dynamic_fields,
            authored_toml,
            enabled,
        });
    }
    Ok(desired)
}

fn apply_script_application(
    world: &mut World,
    entity: Entity,
    mut application: PreparedScriptApplication,
) -> Result<(), PlayError> {
    validate_script_application_state(world, entity, &application)?;
    let has_desired_reference_table = application.references.is_some();
    let desired_types = application
        .desired
        .iter()
        .map(|script| script.type_id)
        .collect::<HashSet<_>>();
    let removals = application
        .current
        .iter()
        .copied()
        .filter(|script| !desired_types.contains(&script.type_id))
        .collect::<Vec<_>>();

    if removals.iter().any(|script| script.gc_handle != 0) {
        let _guard = acacia_scripting_core::ffi::world_ptr::enter_world_ptr(world as *mut World)
            .ok_or_else(|| {
                PlayError::backend("could not enter the managed world while detaching scripts")
            })?;
        for script in removals.iter().filter(|script| script.gc_handle != 0) {
            let status = acacia_scripting_ffi::ffi::script::acacia_script_detach(
                FfiEntity::from(entity),
                FfiScriptTypeId(script.type_id.0),
            );
            require_script_status(status, "detach", script.type_id)?;
        }
    }
    for script in removals.iter().filter(|script| script.gc_handle == 0) {
        let status = unsafe {
            acacia_scripting_ffi::ffi::script::acacia_script_remove_placeholder_from_world(
                world as *mut World,
                FfiEntity::from(entity),
                FfiScriptTypeId(script.type_id.0),
            )
        };
        require_script_status(status, "remove placeholder", script.type_id)?;
    }

    if application.had_reference_table {
        acacia_scripting_core::script_teardown::fire_entity_reference_teardown(world, entity)
            .map_err(|error| {
                PlayError::backend(format!("failed to retire live script references: {error}"))
            })?;
    }
    if let Some(mut references) = application.references.take() {
        references.bind_entity(entity).map_err(|error| {
            PlayError::backend(format!("failed to bind live script references: {error}"))
        })?;
        ScriptReferenceTable::register(world);
        world.add_component(entity, references);
    }

    let mut pending = PendingScriptFields::default();
    let mut enable_updates = Vec::new();
    for desired in &application.desired {
        let existing = application
            .current
            .iter()
            .find(|current| current.type_id == desired.type_id);
        if let Some(existing) = existing {
            let store = world
                .get_resource_mut::<ManagedScriptStore>()
                .expect("preflighted managed script store disappeared");
            let entry = store
                .get_mut(entity, desired.type_id)
                .expect("preflighted managed script entry disappeared");
            entry
                .fixed_fields_mut()
                .copy_from_slice(&desired.fixed_fields);
            store
                .dynamic_fields_mut(entity)
                .expect("managed script entity owns dynamic fields")
                .remove_script(desired.type_id.0);
            let dynamic = store
                .dynamic_fields_mut(entity)
                .expect("managed script entity owns dynamic fields");
            for (name, bytes) in &desired.dynamic_fields {
                dynamic.set(
                    desired.type_id.0,
                    name.clone(),
                    acacia_scripting_core::DynamicFieldValue::binary(bytes.clone()),
                );
            }
            if existing.gc_handle == 0 {
                store
                    .get_mut(entity, desired.type_id)
                    .expect("managed script placeholder remains present")
                    .set_enabled(desired.enabled);
                pending.insert_existing_native(desired.canonical_name.clone());
                pending.set_enabled(&desired.canonical_name, desired.enabled);
            } else if existing.enabled != desired.enabled {
                enable_updates.push((
                    desired.type_id,
                    existing.attachment_identity,
                    desired.enabled,
                ));
            }
        } else {
            pending.insert_authored_with_enabled(
                desired.canonical_name.clone(),
                desired.authored_toml.clone(),
                desired.enabled,
            );
        }
    }

    if pending.is_empty() {
        if application.had_pending_scripts {
            world.remove_component::<PendingScriptFields>(entity);
        }
    } else {
        PendingScriptFields::register(world);
        world.add_component(entity, pending);
    }

    let touched = application.had_reference_table
        || has_desired_reference_table
        || application.had_pending_scripts
        || !application.current.is_empty()
        || !application.desired.is_empty();
    if touched {
        acacia_scripting_ffi::ffi::script::reset_script_packet_storage(world).map_err(|error| {
            PlayError::backend(format!("failed to invalidate live script storage: {error}"))
        })?;
    }
    if !enable_updates.is_empty() {
        let _guard = acacia_scripting_core::ffi::world_ptr::enter_world_ptr(world as *mut World)
            .ok_or_else(|| {
                PlayError::backend("could not enter the managed world while enabling scripts")
            })?;
        for (type_id, attachment_identity, enabled) in enable_updates {
            let status = acacia_scripting_ffi::ffi::script::acacia_script_set_enabled(
                FfiEntity::from(entity),
                FfiScriptTypeId(type_id.0),
                attachment_identity,
                FfiBool::from(enabled),
            );
            require_script_status(status, "set enabled state for", type_id)?;
        }
    }
    Ok(())
}

fn validate_script_application_state(
    world: &World,
    entity: Entity,
    application: &PreparedScriptApplication,
) -> Result<(), PlayError> {
    let current = world.get_resource::<ManagedScriptStore>();
    for expected in &application.current {
        let entry = current
            .and_then(|store| store.get(entity, expected.type_id))
            .ok_or_else(|| {
                PlayError::backend(format!(
                    "script type {:#018x} changed while applying the live node",
                    expected.type_id.0
                ))
            })?;
        if entry.slot().gc_handle != expected.gc_handle
            || entry.attachment_identity() != expected.attachment_identity
            || entry.slot().is_enabled() != expected.enabled
            || entry.fixed_fields().len() != expected.fixed_len
        {
            return Err(PlayError::backend(format!(
                "script type {:#018x} changed while applying the live node",
                expected.type_id.0
            )));
        }
    }
    let actual_count = current
        .map(|store| store.scripts_for_entity(entity).count())
        .unwrap_or(0);
    if actual_count != application.current.len() {
        return Err(PlayError::backend(
            "script topology changed while applying the live node",
        ));
    }
    Ok(())
}

fn require_script_status(
    status: StatusCode,
    operation: &str,
    type_id: ScriptTypeId,
) -> Result<(), PlayError> {
    if status == StatusCode::Ok {
        return Ok(());
    }
    Err(PlayError::backend(format!(
        "failed to {operation} script type {:#018x}: {status:?}",
        type_id.0
    )))
}

fn live_component_update<'a>(
    registry: &'a NodeComponentRegistry,
    name: &str,
    value: &toml::Value,
) -> Result<Option<(&'a NodeComponentDescriptor, toml::Value)>, PlayError> {
    if let Some(descriptor) = registry.get_by_name(name).or_else(|| {
        DescriptorKey::new(name.to_string())
            .ok()
            .and_then(|key| registry.get_by_descriptor_key(&key))
    }) {
        return Ok(Some((descriptor, value.clone())));
    }
    if name.parse::<DescriptorId>().is_err() {
        return Ok(None);
    }
    let payload = try_decode_component_payload(name, value).map_err(|message| {
        PlayError::backend(format!("invalid component payload {name}: {message}"))
    })?;
    let Some(descriptor) = registry.get_by_descriptor_id(payload.descriptor_id) else {
        return Ok(None);
    };
    let fields = decode_component_fields(&descriptor.component_descriptor, &payload.fields)
        .map_err(|message| {
            PlayError::backend(format!(
                "invalid component fields for '{}': {message}",
                descriptor.name
            ))
        })?;
    Ok(Some((descriptor, toml::Value::Table(fields))))
}

/// Rewrite an authoring [`NodeFile`] so its component tables are keyed by
/// descriptor id (the canonical form `load_node_file_into_world` consumes).
///
/// The editor stores components keyed by type name with plain field tables;
/// the runtime stores them keyed by descriptor id with an encoded payload. For
/// each named component we look up its descriptor in the live registry and
/// re-encode. Components whose key already parses as a descriptor id are passed
/// through (the world is already canonical). Unknown component names -- those
/// whose plugin is not loaded in this play tier -- are dropped with a warning
/// rather than failing the whole load.
///
/// `keep_scripts` controls the per-node `scripts` table: when `true` (managed
/// scripting is enabled) the tables are preserved so the loader can produce
/// pending managed-script attachments; when `false` they are dropped with a
/// warning since this tier cannot run C#.
pub(super) fn canonicalize_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    field_map: Option<&FieldMapResource>,
    keep_scripts: bool,
    project_root: &Path,
) -> Result<(NodeFile, Vec<PlayLog>), PlayError> {
    let mut logs = Vec::new();
    let mut resolver = ProjectRegistryResolver::new(
        project_root,
        project_import_cache_dir(project_root),
        "desktop".to_string(),
    );
    let expansion = match field_map {
        Some(field_map) => {
            expand_all_instances_with_field_map(node_file.clone(), &mut resolver, field_map)
        }
        None => expand_all_instances(node_file.clone(), &mut resolver),
    };
    let (mut out, instance_metas) = expansion
        .map_err(|err| PlayError::backend(format!("node instance expansion failed: {err}")))?;
    for meta in instance_metas {
        for warning in meta.warnings {
            logs.push(PlayLog::new(PlayLogLevel::Warn, warning, "play"));
        }
    }
    for node in &mut out.nodes {
        let mut canonical = toml::Table::new();
        for (name, value) in node.components.iter() {
            if name.parse::<DescriptorId>().is_ok() {
                canonical.insert(name.clone(), value.clone());
                continue;
            }
            let descriptor = registry.get_by_name(name).or_else(|| {
                DescriptorKey::new(name.clone())
                    .ok()
                    .and_then(|key| registry.get_by_descriptor_key(&key))
            });
            match descriptor {
                Some(descriptor) => {
                    match encode_component_payload(&descriptor.component_descriptor, value.clone())
                    {
                        Ok(payload) => {
                            canonical
                                .insert(component_storage_key(descriptor.descriptor.id), payload);
                        }
                        Err(err) => logs.push(PlayLog::new(
                            PlayLogLevel::Warn,
                            format!("Skipped component '{name}' on '{}': {err}", node.name),
                            "play",
                        )),
                    }
                }
                None => logs.push(PlayLog::new(
                    PlayLogLevel::Warn,
                    format!(
                        "Skipped component '{name}' on '{}': no runtime descriptor registered.",
                        node.name
                    ),
                    "play",
                )),
            }
        }
        node.components = canonical;

        if !keep_scripts && !node.scripts.is_empty() {
            logs.push(PlayLog::new(
                PlayLogLevel::Warn,
                format!(
                    "Scripts on '{}' are not executed in this preview.",
                    node.name
                ),
                "play",
            ));
            node.scripts = toml::Table::new();
        }
    }
    Ok((out, logs))
}

/// Resolves node `instance` source paths against the project's on-disk
/// `assets.registry`, so an imported model's `#`-fragment sub-asset expands from
/// the import cache while a plain path reads straight from the project. The
/// registry is loaded lazily on the first lookup (worlds with no instances never
/// touch it). All resolution + security semantics live in
/// [`resolve_node_instance_source`]; this is thin per-crate glue for the
/// acacia-node [`NodeInstanceResolver`] trait.
struct ProjectRegistryResolver {
    project_root: PathBuf,
    cache_dir: PathBuf,
    profile: String,
    registry: Option<AssetRegistry>,
    registry_loaded: bool,
    cache: HashMap<String, NodeFile>,
}

impl ProjectRegistryResolver {
    fn new(project_root: &Path, cache_dir: PathBuf, profile: String) -> Self {
        Self {
            project_root: project_root.to_path_buf(),
            cache_dir,
            profile,
            registry: None,
            registry_loaded: false,
            cache: HashMap::new(),
        }
    }

    fn ensure_registry(&mut self) {
        if self.registry_loaded {
            return;
        }
        self.registry_loaded = true;
        self.registry = std::fs::read_to_string(self.project_root.join("assets.registry"))
            .ok()
            .and_then(|text| AssetRegistry::from_toml(&text).ok());
    }
}

impl NodeInstanceResolver for ProjectRegistryResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }
        self.ensure_registry();
        let content = {
            let entries: Vec<NodeInstanceAsset> = self
                .registry
                .as_ref()
                .map(|registry| {
                    registry
                        .all_entries()
                        .iter()
                        .map(|entry| NodeInstanceAsset {
                            id: entry.id,
                            path: entry.path.as_str(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            resolve_node_instance_source(
                &self.project_root,
                &self.cache_dir,
                &self.profile,
                &entries,
                source_path,
            )
            .map_err(NodeError::Io)?
        };
        let node_file: NodeFile = toml::from_str(&content)?;
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use super::*;
    use acacia_asset::profile_cache_path;
    use acacia_core::AssetId;
    use acacia_node::file::{SerializedReferenceEntry, SerializedReferenceTable};
    use acacia_node::{NodeHeader, NodeSettings, Transform2DData, Transform3DData};
    use acacia_scripting_core::field_map::{
        dynamic_binary_to_toml, seal_script_layout_fingerprint, DynamicFieldEntry,
        DynamicFieldKind, FieldBlobEntry, FieldEntry, DYNAMIC_TAG_STRING,
    };
    use acacia_scripting_core::script_host::{CallbackMask, GCHandle};
    use acacia_scripting_core::script_packet::{
        DispatchControlRecord, PacketHeader, PacketStatus, PacketView, ScriptDispatchControl,
        ScriptStorageEpoch, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    };
    use acacia_scripting_core::{ManagedScriptEntry, ScriptDispatcher, ScriptSlot};
    use uuid::Uuid;

    thread_local! {
        static LIVE_APPLY_DISPATCH_EPOCHS: RefCell<Vec<(ScriptDispatchControl, u64)>> = const {
            RefCell::new(Vec::new())
        };
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct AtomicFirstComponent {
        value: i64,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct AtomicLateFailureComponent {
        value: i64,
    }

    fn atomic_component_error(component: &str, message: impl Into<String>) -> NodeError {
        NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: message.into(),
        }
    }

    fn first_component_descriptor() -> NodeComponentDescriptor {
        let serialize: SerializeFn = Arc::new(|world, entity| {
            world
                .get_component::<AtomicFirstComponent>(entity)
                .map(|component| toml::Value::Integer(component.value))
        });
        let deserialize: DeserializeFn = Arc::new(|world, entity, value| {
            let value = value.as_integer().ok_or_else(|| {
                atomic_component_error("AtomicFirstComponent", "expected integer")
            })?;
            world.add_component(entity, AtomicFirstComponent { value });
            Ok(())
        });
        NodeComponentDescriptor::new(
            "AtomicFirst",
            ComponentTypeId::of::<AtomicFirstComponent>(),
            serialize,
            deserialize,
            None,
            Vec::new(),
        )
    }

    fn late_failure_descriptor() -> NodeComponentDescriptor {
        let serialize: SerializeFn = Arc::new(|world, entity| {
            world
                .get_component::<AtomicLateFailureComponent>(entity)
                .map(|component| toml::Value::Integer(component.value))
        });
        let deserialize: DeserializeFn = Arc::new(|world, entity, value| {
            let value = value.as_integer().ok_or_else(|| {
                atomic_component_error("AtomicLateFailureComponent", "expected integer")
            })?;
            let component = AtomicLateFailureComponent { value };
            world.add_component(entity, component);
            if component.value == 99 {
                assert_eq!(
                    world
                        .get_component::<AtomicFirstComponent>(entity)
                        .map(|first| first.value),
                    Some(2),
                    "the earlier component update must have happened before the late failure"
                );
                return Err(atomic_component_error(
                    "AtomicLateFailureComponent",
                    "injected late failure",
                ));
            }
            Ok(())
        });
        NodeComponentDescriptor::new(
            "AtomicLateFailure",
            ComponentTypeId::of::<AtomicLateFailureComponent>(),
            serialize,
            deserialize,
            None,
            Vec::new(),
        )
    }

    unsafe extern "C" fn capture_live_apply_dispatch_epoch(
        packet_ptr: *mut u8,
        packet_len: u32,
    ) -> u32 {
        let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
        let request = PacketHeader::decode(packet).unwrap();
        let view = PacketView::decode_request(packet).unwrap();
        let controls = view
            .records::<DispatchControlRecord>(
                view.header().records_offset,
                view.header().record_count,
                "live apply controls",
            )
            .unwrap();
        LIVE_APPLY_DISPATCH_EPOCHS.with(|captured| {
            captured.borrow_mut().extend(
                controls
                    .iter()
                    .map(|control| (control.control, request.storage_epoch)),
            );
        });
        packet.fill(0);
        PacketHeader {
            opcode: request.opcode,
            flags: PACKET_FLAG_RESPONSE,
            status: PacketStatus::Ok,
            used_bytes: PACKET_HEADER_BYTES as u32,
            required_bytes: PACKET_HEADER_BYTES as u32,
            record_count: 0,
            records_offset: 0,
            payload_offset: 0,
            payload_length: 0,
            request_id: request.request_id,
            transaction_id: 0,
            storage_epoch: request.storage_epoch,
        }
        .encode(packet)
        .unwrap();
        u32::from(PacketStatus::Ok)
    }

    fn single_root_node_file(name: &str) -> NodeFile {
        NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: name.to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: name.to_string(),
                order: 0,
                parent: None,
                dimension: Some("3d".to_string()),
                transform_3d: Some(Transform3DData::default()),
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        }
    }

    fn live_script_entry(type_id: ScriptTypeId) -> FieldBlobEntry {
        seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: type_id.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "Speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: vec![DynamicFieldEntry {
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "Label".to_string(),
                aliases: vec![],
                element_layout: vec![],
                key_layout: vec![],
                value_layout: vec![],
            }],
            default_blob: 1.0f32.to_le_bytes().to_vec(),
            dynamic_defaults: vec![],
        })
        .unwrap()
    }

    fn setup_live_script_world(
        attach: bool,
    ) -> (World, Entity, Uuid, ScriptTypeId, FieldBlobEntry) {
        let mut world = World::new();
        let entity = world.spawn();
        let node_id = world.assign_id(entity);
        world.insert_resource(NodeComponentRegistry::new());
        let type_id = ScriptTypeId(0xA11C_E001);
        let entry = live_script_entry(type_id);
        let mut field_map = FieldMapResource::from_entries(vec![entry.clone()]);
        field_map.register_name("Game.LiveScript".to_string(), type_id.0);
        world.insert_resource(field_map);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            type_id,
            "Game.LiveScript".to_string(),
            entry.layout_fingerprint,
            CallbackMask::NONE,
        );
        script_types.register_field_blob(type_id, 4, 4, 4);
        world.insert_resource(script_types);
        let mut store = ManagedScriptStore::new();
        if attach {
            let slot = ScriptSlot::new(GCHandle(41), FfiEntity::from(entity).0, CallbackMask::NONE);
            store
                .insert(
                    entity,
                    type_id,
                    ManagedScriptEntry::new(slot, 2.0f32.to_le_bytes().to_vec()),
                    4,
                )
                .unwrap();
        }
        world.insert_resource(store);
        (world, entity, node_id, type_id, entry)
    }

    fn live_node(node_id: Uuid, scripts: toml::Table) -> NodeData {
        NodeData {
            id: node_id,
            name: "Live".to_string(),
            order: 0,
            parent: None,
            dimension: None,
            transform_3d: None,
            transform_2d: None,
            components: toml::Table::new(),
            scripts,
            refs: SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }
    }

    fn desired_live_script(speed: f64, label: &str, enabled: bool) -> toml::Table {
        let mut fields = toml::Table::from_iter([
            ("Speed".to_string(), toml::Value::Float(speed)),
            ("Label".to_string(), toml::Value::String(label.to_string())),
        ]);
        acacia_node::set_script_table_enabled(&mut fields, enabled);
        toml::Table::from_iter([("Game.LiveScript".to_string(), toml::Value::Table(fields))])
    }

    /// Play mode canonicalizes worlds through the same project registry resolver,
    /// so a dropped model instanced by its `#`-fragment path must expand from the
    /// import cache instead of failing the whole load.
    #[test]
    fn canonicalize_file_expands_imported_model_fragment_instance() {
        let project = tempfile::tempdir().unwrap();
        let subasset_id = AssetId::new();
        let cache_path = profile_cache_path(
            &project_import_cache_dir(project.path()),
            "desktop",
            subasset_id,
        );
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(
            &cache_path,
            toml::to_string_pretty(&single_root_node_file("Hero")).unwrap(),
        )
        .unwrap();
        std::fs::write(
            project.path().join("assets.registry"),
            format!(
                "[[assets]]\nid = \"{subasset_id}\"\npath = \"assets/hero.glb#node.acacia\"\ntype_name = \"Node\"\n"
            ),
        )
        .unwrap();

        let mut world = single_root_node_file("PlacedHero");
        world.header.name = "World".to_string();
        world.nodes[0].instance = Some("assets/hero.glb#node.acacia".to_string());

        let registry = NodeComponentRegistry::new();
        let (out, _logs) = canonicalize_file(&world, &registry, None, false, project.path())
            .expect("imported-model fragment instance must expand in play");
        assert!(
            out.nodes
                .iter()
                .any(|node| node.name == "PlacedHero" && node.instance.is_none()),
            "the expanded instance root is present with its instance reference cleared"
        );
    }

    #[test]
    fn live_apply_restores_native_state_after_late_component_failure() {
        let mut world = World::new();
        let entity = world.spawn();
        let node_id = world.assign_id(entity);
        world.register_component::<acacia_ecs::Disabled>("Disabled");
        world.register_component::<acacia_ecs::DisabledByParent>("DisabledByParent");
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<acacia_ecs::GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<acacia_ecs::GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<AtomicFirstComponent>("AtomicFirstComponent");
        world.register_component::<AtomicLateFailureComponent>("AtomicLateFailureComponent");
        let original_3d = LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_rotation_y(0.25),
            scale: Vec3::splat(2.0),
        };
        let original_2d = LocalTransform2D {
            position: Vec2::new(4.0, 5.0),
            rotation: 0.5,
            scale: Vec2::splat(3.0),
        };
        world.add_component(entity, original_3d);
        world.add_component(entity, original_2d);
        world.add_component(entity, AtomicLateFailureComponent { value: 3 });
        world.set_active(entity, false);

        let mut registry = NodeComponentRegistry::new();
        registry.register_custom(first_component_descriptor());
        registry.register_custom(late_failure_descriptor());
        world.insert_resource(registry);

        let mut node = live_node(node_id, toml::Table::new());
        node.transform_3d = Some(Transform3DData {
            position: [10.0, 20.0, 30.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [4.0, 4.0, 4.0],
        });
        node.transform_2d = Some(Transform2DData {
            position: [40.0, 50.0],
            rotation: 1.5,
            scale: [5.0, 5.0],
        });
        node.components
            .insert("AtomicFirst".to_string(), toml::Value::Integer(2));
        node.components
            .insert("AtomicLateFailure".to_string(), toml::Value::Integer(99));

        let error = apply_to_live_world(&mut world, &node).unwrap_err();

        assert!(error.to_string().contains("injected late failure"));
        assert!(!world.is_active_in_hierarchy(entity));
        assert_eq!(
            world.get_component::<LocalTransform3D>(entity),
            Some(&original_3d)
        );
        assert_eq!(
            world.get_component::<LocalTransform2D>(entity),
            Some(&original_2d)
        );
        assert!(world
            .get_component::<AtomicFirstComponent>(entity)
            .is_none());
        assert_eq!(
            world.get_component::<AtomicLateFailureComponent>(entity),
            Some(&AtomicLateFailureComponent { value: 3 })
        );
    }

    #[test]
    fn live_apply_replaces_fixed_dynamic_and_enabled_script_state() {
        let (mut world, entity, node_id, type_id, entry) = setup_live_script_world(true);
        let node = live_node(node_id, desired_live_script(7.5, "updated", false));

        apply_to_live_world(&mut world, &node).unwrap();

        let store = world.resource::<ManagedScriptStore>();
        let script = store.get(entity, type_id).unwrap();
        assert_eq!(
            f32::from_le_bytes(script.fixed_fields().try_into().unwrap()),
            7.5
        );
        assert!(!script.slot().is_enabled());
        let dynamic = store
            .dynamic_fields(entity)
            .and_then(|fields| fields.get(type_id.0, "Label"))
            .unwrap();
        assert_eq!(
            dynamic_binary_to_toml(&dynamic.bytes, &entry.dynamic_fields[0])
                .and_then(|value| value.as_str().map(str::to_owned)),
            Some("updated".to_string())
        );
        assert!(world.get_component::<PendingScriptFields>(entity).is_none());
    }

    #[test]
    fn live_apply_invalidates_storage_before_enabled_lifecycle_dispatch() {
        LIVE_APPLY_DISPATCH_EPOCHS.with(|captured| captured.borrow_mut().clear());
        let (mut world, _, node_id, type_id, entry) = setup_live_script_world(true);
        world.resource_mut::<ScriptTypeMap>().register(
            type_id,
            "Game.LiveScript".to_string(),
            entry.layout_fingerprint,
            CallbackMask(CallbackMask::CB_ON_DISABLE),
        );
        let mut dispatcher = ScriptDispatcher::new();
        dispatcher.dispatch_packet = Some(capture_live_apply_dispatch_epoch);
        world.insert_resource(dispatcher);
        let node = live_node(node_id, desired_live_script(8.0, "epoch", false));

        apply_to_live_world(&mut world, &node).unwrap();

        let final_epoch = world.resource::<ScriptStorageEpoch>().get();
        let captured = LIVE_APPLY_DISPATCH_EPOCHS.with(|captured| captured.borrow().clone());
        assert!(captured
            .iter()
            .any(|(control, _)| *control == ScriptDispatchControl::Disable));
        assert!(captured.iter().all(|(_, epoch)| *epoch == final_epoch));
    }

    #[test]
    fn live_apply_stages_missing_disabled_script_attachment() {
        let (mut world, entity, node_id, _, _) = setup_live_script_world(false);
        let node = live_node(node_id, desired_live_script(3.0, "pending", false));

        apply_to_live_world(&mut world, &node).unwrap();

        let pending = world.get_component::<PendingScriptFields>(entity).unwrap();
        assert_eq!(pending.is_enabled("Game.LiveScript"), Some(false));
        assert!(pending.scripts.contains_key("Game.LiveScript"));
    }

    #[test]
    fn live_apply_removes_script_after_registration_disappears() {
        let (mut world, entity, node_id, type_id, _) = setup_live_script_world(true);
        world.insert_resource(ScriptTypeMap::new());
        let node = live_node(node_id, toml::Table::new());

        apply_to_live_world(&mut world, &node).unwrap();

        assert!(!world
            .resource::<ManagedScriptStore>()
            .contains(entity, type_id));
    }

    #[test]
    fn live_apply_rejects_invalid_references_before_mutating_script_storage() {
        let (mut world, entity, node_id, type_id, _) = setup_live_script_world(true);
        let mut node = live_node(node_id, desired_live_script(99.0, "rejected", false));
        node.refs
            .insert(
                1,
                SerializedReferenceEntry::new(0xDEAD_BEEF, vec![], BTreeMap::new()).unwrap(),
            )
            .unwrap();

        let error = apply_to_live_world(&mut world, &node).unwrap_err();

        assert!(error.to_string().contains("unknown concrete type ID"));
        let script = world
            .resource::<ManagedScriptStore>()
            .get(entity, type_id)
            .unwrap();
        assert_eq!(
            f32::from_le_bytes(script.fixed_fields().try_into().unwrap()),
            2.0
        );
        assert!(script.slot().is_enabled());
    }
}
