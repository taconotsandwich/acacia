use std::path::Path;

use acacia_asset::ImportTarget;
use acacia_editor_manifest::ProjectRegistryResolver;
use acacia_editor_play::{PlayError, PlayLog, PlayLogLevel};
use acacia_node::{
    InstanceRootMeta, NodeComponentRegistry, NodeFile, ScriptSchemas, canonicalize_node_components,
    expand_all_instances_with_schemas, remap_expanded_component_references, remap_expanded_script_references,
};
use acacia_script_fields::ScriptReferenceFieldRegistry;
use acacia_script_fields::field_map::FieldMapResource;

/// Expand every node `instance` in a project-authored world.
///
/// An `instance` string is either a project-relative authored `.acacia` path or
/// an imported subasset reference (`<source>#<fragment>`, the form the model
/// importer publishes), which is not a file on disk. Only the project's import
/// registry resolves both, so every play-mode expansion of a project world goes
/// through here. An imported instance that does not decode fails the expansion
/// with [`PlayError::Undecodable`], naming the object to import again.
pub(crate) fn expand_project_instances(
    node_file: &NodeFile,
    field_map: Option<&FieldMapResource>,
    script_fields: &ScriptReferenceFieldRegistry,
    project_root: &Path,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), PlayError> {
    let mut resolver = ProjectRegistryResolver::open(project_root, ImportTarget::default())
        .map_err(|error| PlayError::backend(format!("project import store load failed: {error}")))?;
    let schemas = ScriptSchemas {
        field_map,
        script_fields,
    };
    expand_all_instances_with_schemas(node_file.clone(), &mut resolver, schemas).map_err(|err| {
        let message = format!("node instance expansion failed: {err}");
        match resolver.take_failed_loads().into_iter().next() {
            Some(failed) => PlayError::Undecodable {
                message,
                load: crate::failed_loads::play_failed_load(failed),
            },
            None => PlayError::backend(message),
        }
    })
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
pub(crate) fn canonicalize_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    field_map: Option<&FieldMapResource>,
    script_fields: &ScriptReferenceFieldRegistry,
    keep_scripts: bool,
    project_root: &Path,
) -> Result<(NodeFile, Vec<PlayLog>), PlayError> {
    let mut logs = Vec::new();
    let (mut out, instance_metas) = expand_project_instances(node_file, field_map, script_fields, project_root)?;
    remap_expanded_component_references(&mut out, &instance_metas, registry)
        .and_then(|()| remap_expanded_script_references(&mut out, &instance_metas, script_fields))
        .map_err(|error| PlayError::backend(format!("node instance references: {error}")))?;
    for meta in instance_metas {
        for warning in meta.warnings {
            logs.push(PlayLog::new(PlayLogLevel::Warn, warning, "play"));
        }
    }
    let (mut out, issues) = canonicalize_node_components(&out, registry);
    for issue in issues {
        logs.push(PlayLog::new(PlayLogLevel::Warn, format!("Skipped {issue}."), "play"));
    }
    for node in &mut out.nodes {
        if !keep_scripts && !node.scripts.is_empty() {
            logs.push(PlayLog::new(
                PlayLogLevel::Warn,
                format!("Scripts on '{}' are not executed in this preview.", node.name),
                "play",
            ));
            node.scripts = acacia_binary::Table::new();
        }
    }
    Ok((out, logs))
}
