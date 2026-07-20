/// Parse a node TOML document with the same V1 validation used by the runtime
/// loader.
pub fn parse_node_file(toml_str: &str) -> Result<NodeFile, NodeError> {
    detect_transform_conflicts(toml_str)?;
    let raw: toml::Value = toml::from_str(toml_str)?;
    if let Some(format_version) = raw
        .get("node_file")
        .and_then(|header| header.get("format_version"))
        .and_then(toml::Value::as_integer)
        .and_then(|value| u32::try_from(value).ok())
    {
        require_node_format_v1(format_version)?;
    }
    let node_file = NodeFile::deserialize_v1_unvalidated(toml_str)?;
    validate_node_file_v1(&node_file)?;
    Ok(node_file)
}

/// Require the sole supported node-file format.
pub fn require_node_format_v1(format_version: u32) -> Result<(), NodeError> {
    if format_version != NODE_FILE_FORMAT_V1 {
        return Err(NodeError::UnknownFormatVersion(format_version));
    }
    Ok(())
}

/// Validate an already-decoded node file against the complete V1 contract.
pub fn validate_node_file_v1(node_file: &NodeFile) -> Result<(), NodeError> {
    require_node_format_v1(node_file.header.format_version)?;
    validate_unique_node_ids(&node_file.nodes)?;
    validate_parent_refs(&node_file.nodes)?;
    let dimensions = resolve_typed_node_dimensions(node_file)?;
    validate_dimensional_hierarchy(&node_file.nodes, &dimensions)
}
