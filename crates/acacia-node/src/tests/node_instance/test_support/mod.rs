#[cfg(feature = "dimension-3d")]
use crate::TransformData3D;
use crate::{NodeData, NodeError, NodeFile};
use acacia_core::__private::collections::HashMap;
use uuid::Uuid;

use super::*;

#[cfg(feature = "managed-scripting")]
use acacia_script_fields::field_map::{FieldBlobEntry, FieldEntry, FieldMapResource};

pub(super) fn header() -> crate::file::NodeHeader {
    crate::file::NodeHeader {
        id: Uuid::from_u128(0xAB),
        name: "source".to_string(),
        format_version: crate::NODE_FILE_FORMAT,
        settings: Default::default(),
    }
}

pub(super) fn node(id: u128, name: &str, parent: Option<u128>) -> NodeData {
    NodeData {
        id: Uuid::from_u128(id),
        name: name.into(),
        order: 0,
        parent: parent.map(Uuid::from_u128),
        #[cfg(feature = "dimension-3d")]
        dimension: Some("3d".into()),
        #[cfg(not(feature = "dimension-3d"))]
        dimension: Some("general".into()),
        #[cfg(feature = "dimension-3d")]
        transform_3d: Some(TransformData3D::default()),
        #[cfg(feature = "dimension-2d")]
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: crate::file::SerializedReferenceTable::new(),
        instance: None,
        overrides: None,
    }
}

pub(super) fn with_component(mut n: NodeData, comp: &str, fields: acacia_binary::Table) -> NodeData {
    n.components
        .insert(comp.to_string(), acacia_binary::Value::Table(fields));
    n
}

pub(super) fn table(pairs: &[(&str, acacia_binary::Value)]) -> acacia_binary::Table {
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

pub(super) fn override_delta(mut delta: acacia_binary::Table) -> acacia_binary::Table {
    delta.insert("schema".into(), acacia_binary::Value::Integer(OVERRIDE_SCHEMA));
    delta
}

pub(super) struct MapResolver(pub(super) HashMap<String, NodeFile>);
impl NodeInstanceResolver for MapResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        self.0
            .get(source_path)
            .cloned()
            .ok_or_else(|| NodeError::UnknownComponent(source_path.to_string()))
    }
}

pub(super) fn no_resolver() -> MapResolver {
    MapResolver(HashMap::new())
}

pub(super) fn instance_of(path: &str, id: u128) -> NodeData {
    let mut node = node(id, "instance", None);
    node.instance = Some(path.into());
    node
}

#[cfg(feature = "managed-scripting")]
pub(super) fn canonical_field_map() -> FieldMapResource {
    renamed_field_map(&[])
}

/// [`canonical_field_map`] with `Settings.Value` formerly stored under `former_names`.
#[cfg(feature = "managed-scripting")]
pub(super) fn renamed_field_map(former_names: &[&str]) -> FieldMapResource {
    let mut map = FieldMapResource::from_entries(vec![
        acacia_script_fields::field_map::reflection::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: 1,
            layout_fingerprint: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                former_names: former_names.iter().map(|name| (*name).to_owned()).collect(),
                replication: Default::default(),
                type_tag: 1,
                ecs_offset: 0,
                name: "Settings.Value".to_string(),
            }],
            dynamic_fields: vec![],
            default_blob: vec![0; 4],
            dynamic_defaults: vec![],
        })
        .unwrap(),
    ]);
    map.register_name("Game.Script".into(), 1);
    map
}

#[cfg(feature = "managed-scripting")]
pub(super) fn nested_script(value: i64) -> acacia_binary::Value {
    acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
        "Settings".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Value".into(),
            acacia_binary::Value::Integer(value),
        )])),
    )]))
}

/// Expand with only the managed field map; no script registers former keys.
#[cfg(feature = "managed-scripting")]
pub(super) fn expand_with_field_map(
    node_file: NodeFile,
    resolver: &mut dyn NodeInstanceResolver,
    field_map: &FieldMapResource,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), NodeError> {
    let script_fields = acacia_script_fields::ScriptReferenceFieldRegistry::new();
    let schemas = ScriptSchemas {
        field_map: Some(field_map),
        script_fields: &script_fields,
    };
    expand_all_instances_with_schemas(node_file, resolver, schemas)
}
