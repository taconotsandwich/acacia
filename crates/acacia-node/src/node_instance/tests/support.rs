use std::collections::HashMap;

use super::*;

#[cfg(feature = "scripting")]
use acacia_scripting_core::field_map::{FieldBlobEntry, FieldEntry, FieldMapResource};

pub(super) fn header() -> crate::file::NodeHeader {
    crate::file::NodeHeader {
        id: Uuid::from_u128(0xAB),
        name: "source".to_string(),
        format_version: 1,
        settings: Default::default(),
    }
}

pub(super) fn node(id: u128, name: &str, parent: Option<u128>) -> NodeData {
    NodeData {
        id: Uuid::from_u128(id),
        name: name.to_string(),
        order: 0,
        parent: parent.map(Uuid::from_u128),
        dimension: Some("3d".to_string()),
        transform_3d: Some(Transform3DData::default()),
        transform_2d: None,
        components: toml::Table::new(),
        scripts: toml::Table::new(),
        refs: crate::file::SerializedReferenceTable::new(),
        instance: None,
        overrides: None,
    }
}

pub(super) fn with_component(mut n: NodeData, comp: &str, fields: toml::Table) -> NodeData {
    n.components
        .insert(comp.to_string(), toml::Value::Table(fields));
    n
}

pub(super) fn table(pairs: &[(&str, toml::Value)]) -> toml::Table {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

pub(super) fn override_delta_v1(mut delta: toml::Table) -> toml::Table {
    delta.insert("schema".into(), toml::Value::Integer(OVERRIDE_SCHEMA_V1));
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
    node.instance = Some(path.to_string());
    node
}

#[cfg(feature = "scripting")]
pub(super) fn canonical_field_map() -> FieldMapResource {
    let mut map = FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: 1,
            layout_fingerprint: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                replication: Default::default(),
                type_tag: 1,
                ecs_offset: 0,
                name: "Settings.Value".into(),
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

#[cfg(feature = "scripting")]
pub(super) fn nested_script(value: i64) -> toml::Value {
    toml::Value::Table(toml::Table::from_iter([(
        "Settings".into(),
        toml::Value::Table(toml::Table::from_iter([(
            "Value".into(),
            toml::Value::Integer(value),
        )])),
    )]))
}
