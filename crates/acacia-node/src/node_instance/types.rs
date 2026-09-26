use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::normalize::*;
use crate::file::COMPONENT_FIELDS_FIELD;

/// Per-expanded-node provenance, consumed by the runtime to attach
/// [`crate::NodeInstanceSource`]. `source_node_id` is the id within the source
/// the node came from; `source_path` is that source's path (differs per level
/// for nested instances).
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedNodeMeta {
    pub expanded_id: Uuid,
    pub source_node_id: Uuid,
    pub source_path: String,
    /// Expanded root of the concrete source occurrence that owns this member.
    /// The same source asset may appear more than once in a nested instance;
    /// this scope keeps its internal UUID mapping unambiguous.
    pub source_scope_id: Uuid,
    /// Additional source positions that address this same expanded node. A
    /// nested instance root is addressable both as its nested source root and
    /// as the instance node in its enclosing source.
    pub reference_aliases: Vec<(Uuid, Uuid)>,
}

/// Result of expanding one instance node against its source.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedSubtree {
    /// Expanded, merged, reparented nodes (root first), with `instance`/`overrides` cleared.
    pub nodes: Vec<NodeData>,
    /// Map from source-internal node UUID -> expanded UUID (root maps to the instance id).
    pub source_to_expanded: HashMap<Uuid, Uuid>,
    /// Provenance for every expanded node, in `nodes` order.
    pub meta: Vec<ExpandedNodeMeta>,
    /// Non-fatal issues (e.g. an `overrides.nodes.<uuid>` key matching no source node).
    pub warnings: Vec<String>,
}

/// Deterministic, collision-free expanded id for a source descendant. Pure in
/// `(instance_root, source_node)` so override keys (which reference the
/// source-internal id) stay resolvable across loads.
pub fn remap_descendant_id(instance_root: Uuid, source_node: Uuid) -> Uuid {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(instance_root.as_bytes());
    bytes[16..].copy_from_slice(source_node.as_bytes());
    Uuid::new_v5(&Uuid::NAMESPACE_OID, &bytes)
}

/// Typed view over an instance node's `overrides` delta table.
pub struct OverrideDelta<'a> {
    pub(super) table: Option<&'a acacia_binary::Table>,
}

pub const OVERRIDE_SCHEMA: i64 = 1;

fn invalid_override_shape(path: impl Into<String>, expected: &'static str) -> NodeError {
    NodeError::InvalidOverrideShape {
        path: path.into(),
        expected,
    }
}

fn table_section<'a>(
    table: &'a acacia_binary::Table,
    key: &str,
    path: &str,
) -> Result<Option<&'a acacia_binary::Table>, NodeError> {
    match table.get(key) {
        None => Ok(None),
        Some(acacia_binary::Value::Table(section)) => Ok(Some(section)),
        Some(_) => Err(invalid_override_shape(path, "a table")),
    }
}

fn validate_owner_sections(table: &acacia_binary::Table, path: &str) -> Result<(), NodeError> {
    for section_name in ["components", "scripts"] {
        let section_path = format!("{path}{section_name}");
        let Some(owners) = table_section(table, section_name, &section_path)? else {
            continue;
        };
        for (owner, value) in owners {
            let Some(owner_table) = value.as_table() else {
                return Err(invalid_override_shape(
                    format!("{section_path}.{owner}"),
                    "a field table",
                ));
            };
            if section_name == "components" && owner.parse::<Uuid>().is_ok() {
                if let Some(fields) = owner_table.get(COMPONENT_FIELDS_FIELD) {
                    if !fields.is_table() {
                        return Err(invalid_override_shape(
                            format!("{section_path}.{owner}.{COMPONENT_FIELDS_FIELD}"),
                            "a canonical component field table",
                        ));
                    }
                }
            }
        }
    }
    if let Some(refs) = table.get("refs") {
        let refs_path = format!("{path}refs");
        let refs = refs
            .as_table()
            .ok_or_else(|| invalid_override_shape(&refs_path, "a reference table"))?;
        if let Some((rid, _)) = refs.iter().find(|(_, value)| !value.is_table()) {
            return Err(invalid_override_shape(
                format!("{refs_path}.{rid}"),
                "a reference entry table",
            ));
        }
    }
    Ok(())
}

fn validate_string_array(value: &acacia_binary::Value, path: &str) -> Result<(), NodeError> {
    let values = value
        .as_array()
        .ok_or_else(|| invalid_override_shape(path, "an array of strings"))?;
    if values.iter().any(|value| !value.is_str()) {
        return Err(invalid_override_shape(path, "an array of strings"));
    }
    Ok(())
}

fn validate_override_shape(table: &acacia_binary::Table) -> Result<(), NodeError> {
    validate_owner_sections(table, "")?;
    if let Some(nodes) = table_section(table, "nodes", "nodes")? {
        for (node_key, value) in nodes {
            let _node_id = node_key
                .parse::<Uuid>()
                .map_err(|_| invalid_override_shape(format!("nodes.{node_key}"), "a UUID key"))?;
            let node = value.as_table().ok_or_else(|| {
                invalid_override_shape(format!("nodes.{node_key}"), "a node override table")
            })?;
            let node_path = format!("nodes.{node_key}.");
            validate_owner_sections(node, &node_path)?;
            #[cfg(feature = "dimension-2d")]
            if let Some(transform) =
                table_section(node, "transform_2d", &format!("{node_path}transform_2d"))?
            {
                crate::file::validate_component_table_metadata(transform).map_err(|_| {
                    invalid_override_shape(
                        format!("{node_path}transform_2d.__acacia"),
                        "component metadata with a boolean enabled field",
                    )
                })?;
            }
            #[cfg(not(feature = "dimension-2d"))]
            if node.contains_key("transform_2d") {
                return Err(NodeError::UnavailableDimension {
                    node: _node_id,
                    dimension: "2d",
                });
            }
            #[cfg(feature = "dimension-3d")]
            if let Some(transform) =
                table_section(node, "transform_3d", &format!("{node_path}transform_3d"))?
            {
                crate::file::validate_component_table_metadata(transform).map_err(|_| {
                    invalid_override_shape(
                        format!("{node_path}transform_3d.__acacia"),
                        "component metadata with a boolean enabled field",
                    )
                })?;
            }
            #[cfg(not(feature = "dimension-3d"))]
            if node.contains_key("transform_3d") {
                return Err(NodeError::UnavailableDimension {
                    node: _node_id,
                    dimension: "3d",
                });
            }
        }
    }
    if let Some(structural) = table_section(table, "structural", "structural")? {
        for section_name in ["removed_components", "removed_scripts"] {
            let section_path = format!("structural.{section_name}");
            let Some(removals) = table_section(structural, section_name, &section_path)? else {
                continue;
            };
            for (node_key, value) in removals {
                if node_key != SELF_KEY && node_key.parse::<Uuid>().is_err() {
                    return Err(invalid_override_shape(
                        format!("{section_path}.{node_key}"),
                        "the `self` key or a UUID key",
                    ));
                }
                validate_string_array(value, &format!("{section_path}.{node_key}"))?;
            }
        }
        if let Some(value) = structural.get("removed_nodes") {
            validate_string_array(value, "structural.removed_nodes")?;
            for node in value.as_array().expect("validated as an array") {
                let node = node.as_str().expect("validated as a string");
                node.parse::<Uuid>().map_err(|_| {
                    invalid_override_shape("structural.removed_nodes", "an array of UUID strings")
                })?;
            }
        }
        if let Some(value) = structural.get("added_nodes") {
            let nodes = value.as_array().ok_or_else(|| {
                invalid_override_shape("structural.added_nodes", "an array of node tables")
            })?;
            if nodes.iter().any(|node| !node.is_table()) {
                return Err(invalid_override_shape(
                    "structural.added_nodes",
                    "an array of node tables",
                ));
            }
        }
    }
    Ok(())
}

impl<'a> OverrideDelta<'a> {
    pub fn new(table: Option<&'a acacia_binary::Table>) -> Result<Self, NodeError> {
        if let Some(table) = table {
            let schema = table
                .get("schema")
                .ok_or(NodeError::MissingOverrideSchema)?
                .as_integer()
                .ok_or(NodeError::InvalidOverrideSchemaType)?;
            if schema != OVERRIDE_SCHEMA {
                return Err(NodeError::UnknownOverrideSchema(schema));
            }
            validate_override_shape(table)?;
        }
        Ok(Self { table })
    }

    fn root_section(&self, section: &str) -> Option<&'a acacia_binary::Table> {
        self.table?.get(section)?.as_table()
    }

    fn node_table(&self, node_id: Uuid) -> Option<&'a acacia_binary::Table> {
        self.table?
            .get("nodes")?
            .as_table()?
            .get(&node_id.to_string())?
            .as_table()
    }

    fn node_section(&self, node_id: Uuid, section: &str) -> Option<&'a acacia_binary::Table> {
        self.node_table(node_id)?.get(section)?.as_table()
    }

    /// Component/script field deltas for a node (`is_root` selects the
    /// top-level section vs the `nodes.<uuid>` section).
    pub fn section_for(
        &self,
        is_root: bool,
        node_id: Uuid,
        section: &str,
    ) -> Option<&'a acacia_binary::Table> {
        if is_root {
            self.root_section(section)
        } else {
            self.node_section(node_id, section)
        }
    }

    pub fn value_for(
        &self,
        is_root: bool,
        node_id: Uuid,
        name: &str,
    ) -> Option<&'a acacia_binary::Value> {
        if is_root {
            self.table?.get(name)
        } else {
            self.node_table(node_id)?.get(name)
        }
    }

    /// Descendant transform_3d override (root placement is the node's own transform).
    #[cfg(feature = "dimension-3d")]
    pub fn transform_3d_for(
        &self,
        is_root: bool,
        node_id: Uuid,
    ) -> Option<&'a acacia_binary::Table> {
        if is_root {
            None
        } else {
            self.node_section(node_id, "transform_3d")
        }
    }

    #[cfg(feature = "dimension-2d")]
    pub fn transform_2d_for(
        &self,
        is_root: bool,
        node_id: Uuid,
    ) -> Option<&'a acacia_binary::Table> {
        if is_root {
            None
        } else {
            self.node_section(node_id, "transform_2d")
        }
    }

    fn structural(&self) -> Option<&'a acacia_binary::Table> {
        self.root_section("structural")
    }

    /// Friendly component names removed from the given node key
    /// (`SELF_KEY` for the root, else the source-internal UUID string).
    pub fn removed_components(&self, node_key: &str) -> Vec<String> {
        self.structural()
            .and_then(|s| s.get("removed_components"))
            .and_then(acacia_binary::Value::as_table)
            .and_then(|m| m.get(node_key))
            .and_then(acacia_binary::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn removed_scripts(&self, node_key: &str) -> Vec<String> {
        self.structural()
            .and_then(|s| s.get("removed_scripts"))
            .and_then(acacia_binary::Value::as_table)
            .and_then(|m| m.get(node_key))
            .and_then(acacia_binary::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Node asset-internal node UUIDs to drop from the expansion (descendants drop with them).
    pub fn removed_nodes(&self) -> Vec<Uuid> {
        self.structural()
            .and_then(|s| s.get("removed_nodes"))
            .and_then(acacia_binary::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .filter_map(|s| s.parse::<Uuid>().ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Extra child nodes authored directly on the instance (full `NodeData` tables).
    pub fn added_nodes(&self) -> Vec<&'a acacia_binary::Value> {
        self.structural()
            .and_then(|s| s.get("added_nodes"))
            .and_then(acacia_binary::Value::as_array)
            .map(|arr| arr.iter().collect())
            .unwrap_or_default()
    }

    /// Reject any `dimension` key appearing in a property-override delta. A
    /// node's kind is defined solely by its source file and is never overridable
    /// (see the node-dimensionality spec). The key is checked on the root delta
    /// (keyed by `root_id`) and on every `nodes.<uuid>` section (keyed by that
    /// uuid). Added-node tables legitimately carry `dimension` and are validated
    /// separately as full nodes.
    pub(super) fn reject_dimension_overrides(&self, root_id: Uuid) -> Result<(), NodeError> {
        let Some(table) = self.table else {
            return Ok(());
        };
        if table.contains_key("dimension") {
            return Err(NodeError::DimensionNotOverridable { node: root_id });
        }
        if let Some(nodes) = table.get("nodes").and_then(acacia_binary::Value::as_table) {
            for (key, value) in nodes {
                let is_dim_override = value
                    .as_table()
                    .is_some_and(|t| t.contains_key("dimension"));
                if is_dim_override {
                    let node = key.parse::<Uuid>().unwrap_or_else(|_| Uuid::nil());
                    return Err(NodeError::DimensionNotOverridable { node });
                }
            }
        }
        Ok(())
    }
}
