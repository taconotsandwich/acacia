use std::path::Path;

use acacia_asset::ImportTarget;
use acacia_editor_manifest::ProjectRegistryResolver;
use acacia_editor_play::{PlayError, PlayLog, PlayLogLevel};
use acacia_node::{
    InstanceRootMeta, NodeComponentRegistry, NodeFile, NodeLoadPolicy, ScriptSchemas, canonicalize_node_components,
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
/// through (the world is already canonical). A component whose fields do not
/// fit its descriptor is dropped with a warning.
///
/// `policy` is what the game that loads the file does not load. The components
/// it leaves out are gone from the result, and the file fails when it has one
/// that no file of the game may have, or one unknown to both the policy and
/// `registry`. A picture of the world is no game and has no policy: it does
/// without the components it does not know.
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
    policy: Option<&NodeLoadPolicy>,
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
    if let Some(policy) = policy {
        let mut refused = policy.remove_components(&mut out);
        refused.extend(unknown_components(&out, registry));
        if !refused.is_empty() {
            return Err(PlayError::backend(format!("world load failed: {}", refused.join("; "))));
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

/// A message for each component of `node_file` that `registry` does not know.
fn unknown_components(node_file: &NodeFile, registry: &NodeComponentRegistry) -> Vec<String> {
    let mut unknown = Vec::new();
    for node in &node_file.nodes {
        for key in node.components.keys() {
            if registry.get_by_stored_key(key).is_none() {
                unknown.push(format!(
                    "component '{key}' on node '{}' is unknown: no engine package or plugin of the game registers it",
                    node.name
                ));
            }
        }
    }
    unknown
}
