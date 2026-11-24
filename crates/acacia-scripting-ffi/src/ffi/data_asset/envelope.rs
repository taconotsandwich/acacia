/// Decode a binary `AVAL` payload into its root table.
///
/// Returns a human-readable error when the bytes are not a valid binary value or
/// their root is not a table (a data-asset envelope is always a table).
pub fn decode_binary_table(bytes: &[u8]) -> Result<acacia_binary::Table, String> {
    match acacia_binary::binary_value::decode(bytes) {
        Ok(acacia_binary::Value::Table(table)) => Ok(table),
        Ok(_) => Err("binary data asset root is not a table".to_string()),
        Err(e) => Err(format!("binary data asset decode failed: {e}")),
    }
}

/// Extract the required root `type` envelope field from a baked data asset.
pub(crate) fn extract_type_name(bytes: &[u8]) -> Result<String, String> {
    let table = decode_binary_table(bytes)?;
    match table.get("type") {
        Some(acacia_binary::Value::String(name)) => Ok(name.clone()),
        Some(_) => Err("binary data asset 'type' field is not a string".to_string()),
        None => Err("binary data asset is missing its 'type' field".to_string()),
    }
}
