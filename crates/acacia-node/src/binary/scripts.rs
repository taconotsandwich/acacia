#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn write_scripts_blob(scripts: &acacia_binary::Table) -> Result<Vec<u8>, NodeError> {
    Ok(binary_value::encode(&acacia_binary::Value::Table(scripts.clone())))
}

/// Decode the sole packed scripts representation back into a `scripts` table.
fn read_scripts_blob(bytes: &[u8]) -> Result<acacia_binary::Table, NodeError> {
    match binary_value::decode(bytes)
        .map_err(|error| NodeError::BinaryDe(format!("scripts payload: {error}")))?
    {
        acacia_binary::Value::Table(table) => Ok(table),
        _ => Err(NodeError::BinaryDe(
            "scripts payload is not a table".to_string(),
        )),
    }
}
