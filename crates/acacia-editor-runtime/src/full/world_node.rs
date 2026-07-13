use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_asset::{
    project_import_cache_dir, resolve_node_instance_source, AssetRegistry, NodeInstanceAsset,
};
use acacia_core::Entity;
use acacia_ecs::{LocalTransform2D, LocalTransform3D, World};
use acacia_editor_play::{PlayError, PlayLog, PlayLogLevel};
use acacia_node::file::{
    component_storage_key, decode_component_fields, encode_component_payload,
    try_decode_component_payload,
};
use acacia_node::{
    expand_all_instances, expand_all_instances_with_field_map, script_fields_without_metadata,
    script_table_enabled, NodeComponentDescriptor, NodeComponentRegistry, NodeData, NodeError,
    NodeFile, NodeInstanceResolver,
};
use acacia_scripting::field_map::{dynamic_toml_to_binary, FieldMapResource};
use acacia_scripting_core::field_map::canonicalize_authored_script_table;
use acacia_scripting_core::{DynamicFieldValue, DynamicScriptFields, ScriptTypeId, ScriptTypeMap};
use glam::{Quat, Vec2, Vec3};

pub(super) fn apply_to_live_world(world: &mut World, node: &NodeData) -> Result<(), PlayError> {
    let entity = world
        .lookup_by_id(node.id)
        .ok_or_else(|| PlayError::backend(format!("node '{}' is not loaded in play", node.id)))?;

    if node.components.contains_key("Disabled") {
        return Err(PlayError::backend(
            "component 'Disabled' is not canonical; use 'acacia.core.Disabled'",
        ));
    }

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

    let updates = {
        let registry = world
            .get_resource::<NodeComponentRegistry>()
            .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
        let mut updates = Vec::new();
        for (name, value) in &node.components {
            if name == "acacia.core.Disabled" {
                continue;
            }
            if let Some((descriptor, value)) = live_component_update(registry, name, value)? {
                updates.push((
                    descriptor.name.to_string(),
                    descriptor.deserialize_fn.clone(),
                    value,
                ));
            }
        }
        updates
    };

    for (name, deserialize, value) in updates {
        deserialize(world, entity, &value)
            .map_err(|err| PlayError::backend(format!("failed to apply {name}: {err}")))?;
    }

    apply_script_dynamic_fields(world, entity, node)?;

    world.propagate_active_hierarchy();
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();
    Ok(())
}

fn apply_script_dynamic_fields(
    world: &mut World,
    entity: Entity,
    node: &NodeData,
) -> Result<(), PlayError> {
    if node.scripts.is_empty() {
        return Ok(());
    }
    let updates = {
        let Some(field_map) = world.get_resource::<FieldMapResource>() else {
            return Ok(());
        };
        let Some(script_types) = world.get_resource::<ScriptTypeMap>() else {
            return Ok(());
        };
        let mut updates = Vec::new();
        for (script_name, value) in &node.scripts {
            let Some(script_table) = value.as_table() else {
                continue;
            };
            if !script_table_enabled(script_table) {
                continue;
            }
            let Some(entry) = field_map.get_by_name(script_name) else {
                continue;
            };
            let type_id = ScriptTypeId(entry.type_id);
            let Some(component_id) = script_types.component_id(type_id) else {
                continue;
            };
            if !world.has_component_by_id(entity, component_id) {
                continue;
            }
            let canonical =
                canonicalize_authored_script_table(script_table, entry).map_err(|err| {
                    PlayError::backend(format!(
                        "ambiguous script field aliases for '{script_name}': {err}"
                    ))
                })?;
            let fields = script_fields_without_metadata(&canonical);
            for dynamic in &entry.dynamic_fields {
                let Some(value) = fields.get(&dynamic.name) else {
                    continue;
                };
                let bytes = dynamic_toml_to_binary(value, dynamic).ok_or_else(|| {
                    PlayError::backend(format!(
                        "failed to encode dynamic script field '{}.{}'",
                        script_name, dynamic.name
                    ))
                })?;
                updates.push((entry.type_id, dynamic.name.clone(), bytes));
            }
        }
        updates
    };
    if updates.is_empty() {
        return Ok(());
    }
    if world.get_component::<DynamicScriptFields>(entity).is_none() {
        world.add_component(entity, DynamicScriptFields::default());
    }
    let fields = world
        .get_component_mut::<DynamicScriptFields>(entity)
        .expect("DynamicScriptFields present after ensure");
    for (type_id, field, bytes) in updates {
        fields.set(type_id, field, DynamicFieldValue::binary(bytes));
    }
    Ok(())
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
    use super::*;
    use acacia_asset::profile_cache_path;
    use acacia_core::AssetId;
    use acacia_node::{NodeHeader, NodeSettings, Transform3DData};
    use uuid::Uuid;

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
        let (out, _logs) = canonicalize_file(&world, &registry, false, project.path())
            .expect("imported-model fragment instance must expand in play");
        assert!(
            out.nodes
                .iter()
                .any(|node| node.name == "PlacedHero" && node.instance.is_none()),
            "the expanded instance root is present with its instance reference cleared"
        );
    }
}
