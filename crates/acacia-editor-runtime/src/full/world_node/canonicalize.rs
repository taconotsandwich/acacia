use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_asset::{
    project_import_cache_dir, resolve_node_instance_source, AssetRegistry, NodeInstanceAsset,
    ResolvedNodeInstanceSource,
};
use acacia_editor_play::{PlayError, PlayLog, PlayLogLevel};
use acacia_node::file::{component_storage_key, encode_component_payload};
use acacia_node::{
    expand_all_instances, expand_all_instances_with_field_map, NodeComponentRegistry, NodeError,
    NodeFile, NodeInstanceResolver,
};
use acacia_script_cs::field_map::FieldMapResource;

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
pub(in crate::full) fn canonicalize_file(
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
        acacia_asset::ImportTarget::default().cache_key(),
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
        let mut canonical = acacia_binary::Table::new();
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
            node.scripts = acacia_binary::Table::new();
        }
    }
    Ok((out, logs))
}

/// Resolves node `instance` source paths against the project's on-disk
/// `assets.registry`, so registered imported Node assets expand from their exact
/// packed manifest output while authored `.acacia` paths parse project TOML. The
/// registry is loaded lazily on the first lookup (worlds with no instances never
/// touch it). All resolution and security semantics live in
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
        let source = {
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
        let node_file = match source {
            ResolvedNodeInstanceSource::AuthoredToml(source) => {
                acacia_node::parse_node_file(&source)?
            }
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => {
                acacia_node::binary::read_binary(&bytes)?
            }
        };
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}
