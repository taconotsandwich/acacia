//! Runtime-equivalent component decoding for node packing and `acacia check`.
//!
//! Canonicalization rewrites authored field names to stable `FieldId`s, but it
//! skips omitted fields and never runs a component's deserializer. This module
//! decodes every canonical component through the same `NodeComponentRegistry`,
//! field-id decoder, enablement check and `deserialize_fn` that the runtime
//! uses in `acacia-node`, so a world the runtime refuses to load fails here
//! with the runtime's error plus the file and node.

use std::collections::HashMap;
use std::path::Path;

use acacia_app::{App, SettingsProvider, TagSettings};
use acacia_core::Entity;
use acacia_import::{AuthoringComponents, authoring_components};
use acacia_node::file::{DecodedComponentPayload, decode_component_fields, try_decode_component_payload};
use acacia_node::{
    COMPONENT_ENABLED_FIELD, COMPONENT_METADATA_TABLE, NodeComponentDescriptor, NodeComponentRegistry, NodeData,
    NodeError, NodeFile,
};
use uuid::Uuid;

use super::BuildError;
use super::authoring_registry::register_authoring_ecs_components;

/// Reusable validator that checks node-file components through the same
/// registry and deserializers the runtime uses.
pub struct NodeComponentValidator {
    authoring: AuthoringComponents,
}

impl NodeComponentValidator {
    pub fn new() -> Self {
        Self {
            authoring: authoring_components(),
        }
    }

    /// Fail when `enabled_packages` enables an engine package not compiled into
    /// this build tool.
    pub fn validate_compiled_packages(&self, enabled_packages: &[String]) -> Result<(), BuildError> {
        validate_compiled_build_packages(enabled_packages.iter().map(String::as_str))
    }

    /// Canonicalize and decode every component in `node_file`, returning one
    /// diagnostic per failing component (each naming its node).
    ///
    /// When `project_root` is present, project gameplay tags are loaded from
    /// `<project_root>/settings/project/tags.acaciadata`. When
    /// `enabled_packages` is present, components owned by disabled engine
    /// packages are also reported.
    pub fn validate_node_file(
        &self,
        node_file: &NodeFile,
        project_root: Option<&Path>,
        enabled_packages: Option<&[String]>,
    ) -> Vec<String> {
        let ignore = match project_root.map(acacia_project::ignore::ProjectIgnore::load) {
            Some(Ok(ignore)) => Some(ignore),
            Some(Err(error)) => return vec![error.to_string()],
            None => None,
        };
        let store = project_root.and_then(|root| acacia_asset::ProjectImportStore::open(root).ok());
        self.validate_node_file_with_ignore(
            node_file,
            project_root,
            enabled_packages,
            ignore.as_ref(),
            store.as_ref().map(acacia_asset::ProjectImportStore::registry),
        )
    }

    /// Like [`Self::validate_node_file`], reusing `.acaciaignore` rules and an
    /// asset registry already loaded once for the project.
    pub fn validate_node_file_with_ignore(
        &self,
        node_file: &NodeFile,
        project_root: Option<&Path>,
        enabled_packages: Option<&[String]>,
        ignore: Option<&acacia_project::ignore::ProjectIgnore>,
        asset_registry: Option<&acacia_asset::AssetRegistry>,
    ) -> Vec<String> {
        validate_authored_node_file_with_ignore(
            &self.authoring,
            node_file,
            project_root,
            enabled_packages,
            ignore,
            asset_registry,
        )
    }
}

impl Default for NodeComponentValidator {
    fn default() -> Self {
        Self::new()
    }
}

/// Fail when any package in `requested` needs build features not compiled into
/// this binary.
pub(super) fn validate_compiled_build_packages<'a>(
    requested: impl IntoIterator<Item = &'a str>,
) -> Result<(), BuildError> {
    if let Some(missing) = acacia_engine_packages::first_uncompiled_package(
        acacia_engine_packages::CargoFeatureContext::Build,
        env!("ACACIA_COMPILED_ENGINE_PACKAGES"),
        requested,
    ) {
        return Err(crate::error::AssetBuildError::UncompiledEnginePackage {
            package: missing.package.to_owned(),
            features: missing.features.iter().copied().map(str::to_owned).collect(),
        }
        .into());
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn validate_authored_node_file(
    authoring: &AuthoringComponents,
    node_file: &NodeFile,
    project_root: Option<&Path>,
    enabled_packages: Option<&[String]>,
) -> Vec<String> {
    validate_authored_node_file_with_ignore(authoring, node_file, project_root, enabled_packages, None, None)
}

pub(super) fn validate_authored_node_file_with_ignore(
    authoring: &AuthoringComponents,
    node_file: &NodeFile,
    project_root: Option<&Path>,
    enabled_packages: Option<&[String]>,
    ignore: Option<&acacia_project::ignore::ProjectIgnore>,
    asset_registry: Option<&acacia_asset::AssetRegistry>,
) -> Vec<String> {
    let (canonical, mut issues) = acacia_node::canonicalize_node_components(node_file, authoring.registry());
    if let Some(enabled) = enabled_packages {
        issues.extend(
            authoring.validate_enabled_packages(&canonical, |package| enabled.iter().any(|entry| entry == package)),
        );
    }
    issues.extend(validate_canonical_components(authoring, &canonical, project_root));
    if let Some(ignore) = ignore {
        let instances = canonical
            .nodes
            .iter()
            .filter_map(|node| node.instance.as_deref().map(|instance| (&*node.name, instance)));
        let asset_refs = acacia_node::collect_resolvable_node_asset_references(authoring.registry(), &canonical)
            .unwrap_or_default()
            .into_iter()
            .map(|reference| (reference.id, reference.location()));
        issues.extend(ignore.validate_node_references(instances, asset_refs, asset_registry));
    }
    issues
}

/// Decode every canonical (`DescriptorId`-keyed) component in `node_file`
/// through the runtime's registry and deserializers, returning one diagnostic
/// per failing component, each naming its node.
pub(super) fn validate_canonical_components(
    authoring: &AuthoringComponents,
    node_file: &NodeFile,
    project_root: Option<&Path>,
) -> Vec<String> {
    if node_file.nodes.is_empty() {
        return Vec::new();
    }

    let mut app = App::new();
    register_authoring_ecs_components(&mut app);
    install_tag_registry(&mut app, project_root);

    let skeleton = strip_for_skeleton_load(node_file);
    let empty_registry = NodeComponentRegistry::new();
    let load = match acacia_node::load::components::load_node_file(&mut app.world, &empty_registry, &skeleton) {
        Ok(load) => load,
        Err(error) => return vec![error.to_string()],
    };

    let node_by_id: HashMap<Uuid, &NodeData> = node_file.nodes.iter().map(|node| (node.id, node)).collect();
    let mut issues = Vec::new();
    for entity in load.all_entities {
        let Some(node_id) = app.world.get_entity_id(entity) else {
            continue;
        };
        let Some(node) = node_by_id.get(&node_id) else {
            continue;
        };
        for (component_key, value) in &node.components {
            if let Err(error) = decode_canonical_component(&mut app, authoring.registry(), entity, component_key, value)
            {
                issues.push(format!("node '{}': {error}", node.name));
            }
        }
    }
    issues
}

fn strip_for_skeleton_load(node_file: &NodeFile) -> NodeFile {
    NodeFile {
        header: node_file.header.clone(),
        nodes: node_file
            .nodes
            .iter()
            .map(|node| {
                let mut stripped = node.clone();
                stripped.components = acacia_binary::Table::new();
                stripped.scripts = acacia_binary::Table::new();
                stripped.refs = Default::default();
                stripped.instance = None;
                stripped.overrides = None;
                stripped
            })
            .collect(),
    }
}

fn install_tag_registry(app: &mut App, project_root: Option<&Path>) {
    let settings = project_root
        .map(|root| root.join("settings/project/tags.acaciadata"))
        .filter(|path| path.is_file())
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|content| toml::from_str::<acacia_binary::Table>(&content).ok())
        .and_then(|table| TagSettings::from_settings_table(&table).ok())
        .unwrap_or_default();
    if let Ok(apply) = settings.prepare_apply(&app.world) {
        apply(&mut app.world);
    }
}

fn validate_component_enablement(
    app: &App,
    descriptor: &NodeComponentDescriptor,
    value: &acacia_binary::Value,
) -> Result<(), NodeError> {
    if !app.world.component_is_enableable(descriptor.type_id)
        && value
            .as_table()
            .and_then(|table| table.get(COMPONENT_METADATA_TABLE))
            .and_then(acacia_binary::Value::as_table)
            .is_some_and(|metadata| metadata.contains_key(COMPONENT_ENABLED_FIELD))
    {
        return Err(NodeError::ComponentDeserialize {
            component: descriptor.name.to_string(),
            message: "component does not support enablement metadata".to_string(),
        });
    }
    Ok(())
}

fn resolve_component_for_payload<'a>(
    registry: &'a NodeComponentRegistry,
    payload: &DecodedComponentPayload,
) -> Result<&'a NodeComponentDescriptor, NodeError> {
    if let Some(descriptor) = registry.get_by_descriptor_id(payload.descriptor_id) {
        return Ok(descriptor);
    }
    if let Some(group) = registry.group_by_descriptor_id(payload.descriptor_id) {
        let members = registry.group_members(group);
        if !members.is_empty() {
            return Err(NodeError::ComponentGroup {
                group: group.as_str().to_string(),
                members: members.join(" or "),
            });
        }
    }
    Err(NodeError::UnknownComponent(payload.descriptor_id.to_string()))
}

fn decode_canonical_component(
    app: &mut App,
    registry: &NodeComponentRegistry,
    entity: Entity,
    component_key: &str,
    value: &acacia_binary::Value,
) -> Result<(), NodeError> {
    let payload =
        try_decode_component_payload(component_key, value).map_err(|error| NodeError::ComponentDeserialize {
            component: component_key.to_string(),
            message: error.to_string(),
        })?;
    let descriptor = resolve_component_for_payload(registry, &payload)?;
    validate_component_enablement(app, descriptor, value)?;
    let fields = decode_component_fields(&descriptor.component_descriptor, &payload.fields).map_err(|error| {
        NodeError::ComponentDeserialize {
            component: descriptor.name.to_string(),
            message: error.to_string(),
        }
    })?;
    (descriptor.deserialize_fn)(&mut app.world, entity, &acacia_binary::Value::Table(fields))?;
    if app.world.component_is_enableable(descriptor.type_id) {
        app.world
            .set_instance_enabled_by_id(entity, descriptor.type_id, 0, payload.enabled);
    }
    Ok(())
}
