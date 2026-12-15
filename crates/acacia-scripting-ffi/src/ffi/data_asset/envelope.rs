use std::fmt;

/// Failure decoding a binary `AVAL` data-asset envelope.
#[derive(Debug)]
pub enum BinaryTableError {
    /// The binary value decoder rejected the bytes.
    Decode(acacia_binary::BinaryError),
    /// The decoded root value was not a table.
    RootNotTable,
    /// The root table has no `type` field.
    MissingTypeField,
    /// The root table's `type` field is not a string.
    TypeFieldNotString,
}

impl fmt::Display for BinaryTableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(error) => write!(f, "binary data asset decode failed: {error}"),
            Self::RootNotTable => f.write_str("binary data asset root is not a table"),
            Self::MissingTypeField => f.write_str("binary data asset is missing its 'type' field"),
            Self::TypeFieldNotString => f.write_str("binary data asset 'type' field is not a string"),
        }
    }
}

impl std::error::Error for BinaryTableError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decode(error) => Some(error),
            Self::RootNotTable | Self::MissingTypeField | Self::TypeFieldNotString => None,
        }
    }
}

/// Decode a binary `AVAL` payload into its root table.
///
/// Returns a [`BinaryTableError`] when the bytes are not a valid binary value or
/// their root is not a table (a data-asset envelope is always a table).
pub fn decode_binary_table(bytes: &[u8]) -> Result<acacia_binary::Table, BinaryTableError> {
    match acacia_binary::binary_value::decode(bytes) {
        Ok(acacia_binary::Value::Table(table)) => Ok(table),
        Ok(_) => Err(BinaryTableError::RootNotTable),
        Err(error) => Err(BinaryTableError::Decode(error)),
    }
}

/// Extract the required root `type` envelope field from a baked data asset.
pub(crate) fn extract_type_name(bytes: &[u8]) -> Result<String, BinaryTableError> {
    let table = decode_binary_table(bytes)?;
    match table.get("type") {
        Some(acacia_binary::Value::String(name)) => Ok(name.clone()),
        Some(_) => Err(BinaryTableError::TypeFieldNotString),
        None => Err(BinaryTableError::MissingTypeField),
    }
}
