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
fn read_scripts_blob<'a>(
    bytes: &[u8],
    entries: &Entries<'a>,
    context: ReadContext<'a>,
) -> Result<acacia_binary::Table, ReadFault<'a>> {
    let value = decode_packed_value(bytes, entries).map_err(|error| ReadFault::Context {
        context,
        issue: ReadContextIssue::Binary(error),
    })?;
    match value {
        acacia_binary::Value::Table(table) => Ok(table),
        _ => Err(ReadFault::Context {
            context,
            issue: ReadContextIssue::Static("payload is not a table"),
        }),
    }
}
