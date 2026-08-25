#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn write_scripts_blob(
    scripts: &acacia_binary::Table,
    counts: &ValueStringCounts,
    entries: &mut EntryBuilder,
) -> Result<Vec<u8>, NodeError> {
    encode_packed_value(
        &acacia_binary::Value::Table(scripts.clone()),
        counts,
        entries,
    )
}

/// Decode the sole packed scripts representation back into a `scripts` table.
fn read_scripts_blob(bytes: &[u8], entries: &Entries<'_>) -> Result<acacia_binary::Table, String> {
    match decode_packed_value(bytes, entries)? {
        acacia_binary::Value::Table(table) => Ok(table),
        _ => Err("scripts payload is not a table".to_string()),
    }
}
