use crate::error::NodeError;
use crate::file::{NODE_FILE_FORMAT, NodeFile};

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::validation::detect_transform_conflicts;
use super::validation::{
    resolve_typed_node_dimensions, validate_dimensional_hierarchy, validate_parent_refs, validate_unique_node_ids,
};

/// Parse an authored node document and apply the same validation used by the
/// binary packer and runtime reader.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn parse_node_file(toml_str: &str) -> Result<NodeFile, NodeError> {
    detect_transform_conflicts(toml_str)?;
    let raw: acacia_binary::Value = toml::from_str(toml_str)?;
    if let Some(format_version) = raw
        .get("node_file")
        .and_then(|header| header.get("format_version"))
        .and_then(acacia_binary::Value::as_integer)
        .and_then(|value| u32::try_from(value).ok())
    {
        require_node_format(format_version)?;
    }
    let node_file = NodeFile::deserialize_unvalidated(toml_str)?;
    validate_node_file(&node_file)?;
    Ok(node_file)
}

/// Require the sole supported node-file format.
pub fn require_node_format(format_version: u32) -> Result<(), NodeError> {
    if format_version != NODE_FILE_FORMAT {
        return Err(NodeError::UnknownFormatVersion(format_version));
    }
    Ok(())
}

/// Validate an already-decoded node file against the complete format contract.
pub fn validate_node_file(node_file: &NodeFile) -> Result<(), NodeError> {
    require_node_format(node_file.header.format_version)?;
    validate_unique_node_ids(&node_file.nodes)?;
    validate_parent_refs(&node_file.nodes)?;
    let dimensions = resolve_typed_node_dimensions(node_file)?;
    validate_dimensional_hierarchy(&node_file.nodes, &dimensions)
}
