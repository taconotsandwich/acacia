use std::collections::HashMap;
use std::path::Path;

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_asset::{ImportTarget, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource};
use acacia_editor_play::{PlayError, PlayLog, PlayLogLevel};
use acacia_node::file::{component_storage_key, encode_component_payload};
use acacia_node::{
    InstanceRootMeta, NodeComponentRegistry, NodeError, NodeFile, NodeInstanceResolver,
    ScriptSchemas, expand_all_instances_with_schemas,
};
use acacia_script_cs::field_map::FieldMapResource;
use acacia_scripting_core::ScriptReferenceFieldRegistry;

/// Expand every node `instance` in a project-authored world.
///
/// An `instance` string is either a project-relative authored `.acacia` path or
/// an imported subasset reference (`<source>#<fragment>`, the form the model
/// importer publishes), which is not a file on disk. Only the project's import
/// registry resolves both, so every play-mode expansion of a project world goes
/// through here.
pub(in crate::full) fn expand_project_instances(
    node_file: &NodeFile,
    field_map: Option<&FieldMapResource>,
    script_fields: &ScriptReferenceFieldRegistry,
    project_root: &Path,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), PlayError> {
    let mut resolver = ProjectRegistryResolver::open(project_root, ImportTarget::default())
        .map_err(|error| {
            PlayError::backend(format!("project import store load failed: {error}"))
        })?;
    let schemas = ScriptSchemas {
        field_map,
        script_fields,
    };
    expand_all_instances_with_schemas(node_file.clone(), &mut resolver, schemas)
        .map_err(|err| PlayError::backend(format!("node instance expansion failed: {err}")))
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
pub(in crate::full) fn canonicalize_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    field_map: Option<&FieldMapResource>,
    script_fields: &ScriptReferenceFieldRegistry,
    keep_scripts: bool,
    project_root: &Path,
) -> Result<(NodeFile, Vec<PlayLog>), PlayError> {
    let mut logs = Vec::new();
    let (mut out, instance_metas) =
        expand_project_instances(node_file, field_map, script_fields, project_root)?;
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

/// Resolves node `instance` source paths against one immutable project-import
/// generation, so imported Node assets and their registry entries cannot drift
/// while authored `.acacia` paths continue to parse project TOML.
struct ProjectRegistryResolver {
    source_resolver: ProjectNodeInstanceSourceResolver,
    cache: HashMap<String, NodeFile>,
}

impl ProjectRegistryResolver {
    fn open(project_root: &Path, target: ImportTarget) -> Result<Self, std::io::Error> {
        Ok(Self {
            source_resolver: ProjectNodeInstanceSourceResolver::open(project_root, target)?,
            cache: HashMap::new(),
        })
    }
}

impl NodeInstanceResolver for ProjectRegistryResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }
        let source = self
            .source_resolver
            .resolve(source_path)
            .map_err(NodeError::Io)?;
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
