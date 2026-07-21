#[cfg(feature = "acacia-input")]
use acacia_input::config::InputConfig;

/// Strip the `type = "..."` line from a TOML string, leaving the rest for
/// direct parsing as an InputConfig.
#[cfg(any(feature = "acacia-input", test))]
pub(crate) fn strip_type_line(toml: &str) -> String {
    // Remove only the root-level `type = "..."` envelope line (the asset type the catalog
    // dispatches on). A TOML table header ends the root section: per-table `type = "..."`
    // fields below it -- e.g. an input action's `type = "Vector2"` -- are real config data
    // and must be preserved for the downstream parser.
    let mut in_tables = false;
    let mut stripped = false;
    toml.lines()
        .filter(|line| {
            let t = line.trim();
            if t.starts_with('[') {
                in_tables = true;
            }
            if !in_tables
                && !stripped
                && t.starts_with("type")
                && t.contains('=')
                && t.contains('"')
            {
                stripped = true;
                return false;
            }
            true
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn extract_type_name(toml: &str) -> Option<String> {
    for line in toml.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("type") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim();
                if rest.starts_with('"') && rest.ends_with('"') && rest.len() >= 2 {
                    return Some(rest[1..rest.len() - 1].to_owned());
                }
            }
        }
    }
    None
}

/// The 4-byte magic marking a binary `AVAL` value payload (as opposed to TOML
/// text). Mirrors the header written by `acacia_loader::binary_value` so the
/// bridge can sniff a payload's format without a full decode.
const BINARY_VALUE_MAGIC: [u8; 4] = *b"AVAL";

/// Whether `bytes` begins with the binary `AVAL` value magic.
pub(crate) fn is_binary_value(bytes: &[u8]) -> bool {
    bytes.starts_with(&BINARY_VALUE_MAGIC)
}

/// Decode a binary `AVAL` payload into its root table.
///
/// Returns a human-readable error when the bytes are not a valid binary value or
/// their root is not a table (a data-asset envelope is always a table).
fn decode_binary_table(bytes: &[u8]) -> Result<toml::Table, String> {
    match acacia_loader::binary_value::decode(bytes) {
        Ok(toml::Value::Table(table)) => Ok(table),
        Ok(_) => Err("binary data asset root is not a table".to_string()),
        Err(e) => Err(format!("binary data asset decode failed: {e}")),
    }
}

/// Extract the root `type` envelope field from either a binary `AVAL` payload or
/// a TOML-text payload, dispatching on the leading magic. Returns `None` when the
/// field is absent (or the payload cannot be interpreted), mirroring the
/// text-only [`extract_type_name`] contract.
pub(crate) fn extract_type_name_any(bytes: &[u8]) -> Option<String> {
    if is_binary_value(bytes) {
        let table = decode_binary_table(bytes).ok()?;
        match table.get("type") {
            Some(toml::Value::String(name)) => Some(name.clone()),
            _ => None,
        }
    } else {
        extract_type_name(std::str::from_utf8(bytes).ok()?)
    }
}

/// Decode a binary `AVAL` input payload into an [`InputConfig`], dropping the root
/// `type` envelope field before deserializing the remaining table -- the binary
/// analogue of the text path's [`strip_type_line`] + `InputConfig::from_asset_toml`.
#[cfg(feature = "acacia-input")]
pub(crate) fn input_config_from_binary(bytes: &[u8]) -> Result<InputConfig, String> {
    let mut table = decode_binary_table(bytes)?;
    table.remove("type");
    toml::Value::Table(table)
        .try_into()
        .map_err(|e: toml::de::Error| format!("input config parse failed: {e}"))
}
