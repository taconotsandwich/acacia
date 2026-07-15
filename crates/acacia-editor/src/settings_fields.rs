//! Project-settings inspector field machinery.
//!
//! The editor can inspect and edit a project's scoped settings files
//! TOML files schema-driven. The schemas themselves come from
//! [`acacia_app::SettingsSchema`] values that the *shell* injects at construction
//! (one per registered settings provider). editor-core only depends on the
//! lightweight schema description types from `acacia-app`; it never links the
//! input/audio/physics provider crates.
//!
//! This module owns:
//! * [`SettingsCategory`] — the injected `(key, label, schema)` triple.
//! * the mapping from a [`SettingsFieldType`] onto an inspector widget kind.
//! * the small set of *fixed-size CSV array* fields whose single schema field is
//!   expanded into one indexed inspector row per slot (currently only the 32
//!   layer-name slots of the `layers` category's `layer_names` field).

use acacia_app::{
    SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema, SettingsScope,
};

/// One settings category the inspector can target: its TOML file stem
/// (`key` -> `settings/<scope>/<key>.acaciadata`), the human label shown as the
/// inspector section group, and the schema describing its fields.
///
/// The shell supplies a `Vec<SettingsCategory>` to the [`EditorService`] at
/// construction; editor-core keeps the list verbatim and renders one inspector
/// section per category.
///
/// [`EditorService`]: crate::service::EditorService
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsCategory {
    /// Physical settings scope containing the category file.
    pub scope: SettingsScope,
    /// Stable settings key, e.g. `"layers"`.
    pub key: String,
    /// Human-readable label used as the inspector section group name. Must not be
    /// `"Asset"` (the shell auto-promotes an `"Asset"` group).
    pub label: String,
    /// The schema describing this category's editable fields.
    pub schema: SettingsSchema,
    /// Serialized `type` header to emit if the editor creates the backing file.
    pub type_name: Option<String>,
}

impl SettingsCategory {
    pub fn new(key: impl Into<String>, label: impl Into<String>, schema: SettingsSchema) -> Self {
        Self {
            scope: SettingsScope::Project,
            key: key.into(),
            label: label.into(),
            schema,
            type_name: None,
        }
    }

    pub fn with_scope(mut self, scope: SettingsScope) -> Self {
        self.scope = scope;
        self
    }

    pub fn with_type_name(mut self, type_name: impl Into<String>) -> Self {
        self.type_name = Some(type_name.into());
        self
    }
}

/// A fixed-size array field whose single schema entry is rendered as one indexed
/// inspector row per slot. The stored TOML value is a *comma-separated string*
/// (not a TOML array): slot `i` is the `i`-th comma-separated token. Writing
/// `field_key[i]` splices the new token into slot `i` and rejoins the list, so
/// the other slots are preserved.
struct IndexedCsvField {
    /// The settings category key (file stem) this field belongs to.
    category_key: &'static str,
    /// The schema field key whose value is a fixed-size CSV list.
    field_key: &'static str,
    /// Number of fixed slots (rows) to render.
    len: usize,
}

/// The complete set of fixed-size CSV array fields. Hand-maintained: a new
/// CSV-backed settings field must be added here to render as indexed rows.
const INDEXED_CSV_FIELDS: &[IndexedCsvField] = &[IndexedCsvField {
    category_key: "layers",
    field_key: "layer_names",
    len: 32,
}];

/// If `(category_key, field_key)` names a fixed-size CSV array field, return its
/// slot count; otherwise `None`.
pub fn indexed_csv_len(category_key: &str, field_key: &str) -> Option<usize> {
    INDEXED_CSV_FIELDS
        .iter()
        .find(|field| field.category_key == category_key && field.field_key == field_key)
        .map(|field| field.len)
}

/// Map a [`SettingsFieldType`] onto the inspector widget kind, the enum variants
/// (empty unless the field is an enum), and whether the row is editable. Mirrors
/// [`crate::state::editor_kind_for_field`] for the settings field vocabulary:
/// every settings field type is inline-editable. Numeric fields (`Int`/`Float`)
/// surface as `"text"` widgets, the same convention component numeric fields use.
pub fn editor_kind_for_settings_field(
    field_type: &SettingsFieldType,
    variants: &Option<Vec<String>>,
) -> (&'static str, Vec<String>, bool) {
    match field_type {
        SettingsFieldType::Bool => ("bool", Vec::new(), true),
        SettingsFieldType::Enum => ("enum", variants.clone().unwrap_or_default(), true),
        SettingsFieldType::Int | SettingsFieldType::Float | SettingsFieldType::String => {
            ("text", Vec::new(), true)
        }
        SettingsFieldType::Vec2 => ("vec2", Vec::new(), true),
        SettingsFieldType::Vec3 => ("vec3", Vec::new(), true),
        SettingsFieldType::AssetRef { .. } => ("asset", Vec::new(), true),
    }
}

pub fn asset_type_for_settings_field(field_type: &SettingsFieldType) -> Option<String> {
    match field_type {
        SettingsFieldType::AssetRef { asset_type } => asset_type.clone(),
        _ => None,
    }
}

/// The default inspector label for the `i`-th slot of an indexed CSV field. The
/// base label is suffixed with the slot index, e.g. `"Layer Names 3"`.
pub fn indexed_label(base_label: &str, index: usize) -> String {
    format!("{base_label} {index}")
}

/// The `field_key` a settings inspector row reports on commit: the category key
/// (TOML file stem) and the field key joined with `/`, e.g. `layers/layer_names`
/// or `player/default_width`. The category lives in the `field_key` (not the
/// inspector target id, which is empty for the project-settings target) so the
/// shell can route a settings edit with the `field_key` alone, exactly as it
/// routes an asset edit. Indexed CSV rows further suffix the field key with
/// `[i]`, e.g. `layers/layer_names[3]`.
pub fn qualified_field_key(category_key: &str, field_key: &str) -> String {
    format!("{category_key}/{field_key}")
}

/// Split a qualified settings `field_key` (`<category>/<field>`) into its
/// category key and the remaining field key. Returns `None` when the separator
/// is absent or either side is empty. The field side may still carry an `[i]`
/// index suffix, which [`parse_indexed_field_key`] strips.
pub fn parse_qualified_field_key(qualified: &str) -> Option<(&str, &str)> {
    let (category, field) = qualified.split_once('/')?;
    if category.is_empty() || field.is_empty() {
        return None;
    }
    Some((category, field))
}

/// The `field_key` an indexed CSV row reports on commit: `base_key[i]`, e.g.
/// `layer_names[3]`. The write path parses this back into `(base_key, index)`.
pub fn indexed_field_key(base_key: &str, index: usize) -> String {
    format!("{base_key}[{index}]")
}

/// Parse an indexed `field_key` of the form `name[i]` into its base key and
/// slot index. Returns `None` for a plain (non-indexed) key.
pub fn parse_indexed_field_key(field_key: &str) -> Option<(&str, usize)> {
    let open = field_key.find('[')?;
    let close = field_key.strip_suffix(']')?.len();
    if close <= open {
        return None;
    }
    let base = &field_key[..open];
    let index: usize = field_key[open + 1..close].parse().ok()?;
    Some((base, index))
}

/// Clamp a parsed numeric `value` into `range` (inclusive). Non-finite inputs are
/// left untouched; the caller validates those separately.
pub fn clamp_to_range(value: f64, range: &SettingsRange) -> f64 {
    if !value.is_finite() {
        return value;
    }
    value.clamp(range.min, range.max)
}

/// Validate and normalize a scalar `value` for `field`, applying the field type's
/// parse rules and the optional [`SettingsRange`] clamp. Returns the normalized
/// string to write into the TOML document, or an error message on a parse
/// failure. Bool/enum/string fields pass through (enum membership is *not*
/// enforced here so an empty value can clear the row); only numeric fields parse
/// and clamp.
pub fn normalize_scalar_value(
    field: &SettingsFieldDef,
    value: &str,
) -> Result<NormalizedValue, String> {
    let trimmed = value.trim();
    match field.field_type {
        SettingsFieldType::Bool => {
            let parsed: bool = trimmed
                .parse()
                .map_err(|_| format!("expected 'true' or 'false', got '{trimmed}'"))?;
            Ok(NormalizedValue::Bool(parsed))
        }
        SettingsFieldType::Int => {
            let parsed: i64 = trimmed
                .parse()
                .map_err(|err| format!("invalid integer: {err}"))?;
            let clamped = match &field.range {
                Some(range) => clamp_to_range(parsed as f64, range).round() as i64,
                None => parsed,
            };
            Ok(NormalizedValue::Int(clamped))
        }
        SettingsFieldType::Float => {
            let parsed: f64 = trimmed
                .parse()
                .map_err(|err| format!("invalid number: {err}"))?;
            if !parsed.is_finite() {
                return Err(format!("number must be finite, got '{trimmed}'"));
            }
            let clamped = match &field.range {
                Some(range) => clamp_to_range(parsed, range),
                None => parsed,
            };
            Ok(NormalizedValue::Float(clamped))
        }
        SettingsFieldType::Enum
        | SettingsFieldType::String
        | SettingsFieldType::AssetRef { .. } => Ok(NormalizedValue::Str(trimmed.to_string())),
        SettingsFieldType::Vec2 => Ok(NormalizedValue::FloatArray(parse_float_list(trimmed, 2)?)),
        SettingsFieldType::Vec3 => Ok(NormalizedValue::FloatArray(parse_float_list(trimmed, 3)?)),
    }
}

/// A normalized, validated settings value ready to be written into a TOML
/// document.
#[derive(Clone, Debug, PartialEq)]
pub enum NormalizedValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    FloatArray(Vec<f64>),
}

fn parse_float_list(value: &str, expected: usize) -> Result<Vec<f64>, String> {
    let parts: Vec<&str> = value
        .split([',', ' '])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != expected {
        return Err(format!(
            "expected {expected} comma-separated numbers, got {}",
            parts.len()
        ));
    }
    let mut out = Vec::with_capacity(expected);
    for part in parts {
        let parsed: f64 = part
            .trim()
            .parse()
            .map_err(|err| format!("invalid number '{part}': {err}"))?;
        if !parsed.is_finite() {
            return Err(format!("number must be finite, got '{part}'"));
        }
        out.push(parsed);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn float_field(range: Option<SettingsRange>) -> SettingsFieldDef {
        SettingsFieldDef {
            key: "f".to_string(),
            label: "F".to_string(),
            field_type: SettingsFieldType::Float,
            tooltip: None,
            range,
            variants: None,
        }
    }

    #[test]
    fn indexed_csv_len_known_and_unknown() {
        assert_eq!(indexed_csv_len("layers", "layer_names"), Some(32));
        assert_eq!(indexed_csv_len("layers", "other"), None);
        assert_eq!(indexed_csv_len("player", "layer_names"), None);
    }

    #[test]
    fn indexed_key_round_trip() {
        let key = indexed_field_key("layer_names", 7);
        assert_eq!(key, "layer_names[7]");
        assert_eq!(parse_indexed_field_key(&key), Some(("layer_names", 7)));
        assert_eq!(parse_indexed_field_key("plain"), None);
        assert_eq!(parse_indexed_field_key("bad[x]"), None);
    }

    #[test]
    fn qualified_key_round_trip() {
        let key = qualified_field_key("player", "default_width");
        assert_eq!(key, "player/default_width");
        assert_eq!(
            parse_qualified_field_key(&key),
            Some(("player", "default_width"))
        );
        // The field side keeps its index suffix for the indexed-CSV write path.
        assert_eq!(
            parse_qualified_field_key("layers/layer_names[3]"),
            Some(("layers", "layer_names[3]"))
        );
        assert_eq!(parse_qualified_field_key("noslash"), None);
        assert_eq!(parse_qualified_field_key("/empty"), None);
        assert_eq!(parse_qualified_field_key("empty/"), None);
    }

    #[test]
    fn clamp_applies_range() {
        let range = SettingsRange { min: 0.0, max: 1.0 };
        assert_eq!(clamp_to_range(2.0, &range), 1.0);
        assert_eq!(clamp_to_range(-1.0, &range), 0.0);
        assert_eq!(clamp_to_range(0.5, &range), 0.5);
    }

    #[test]
    fn normalize_float_clamps_to_range() {
        let field = float_field(Some(SettingsRange { min: 0.0, max: 1.0 }));
        assert_eq!(
            normalize_scalar_value(&field, "5").unwrap(),
            NormalizedValue::Float(1.0)
        );
    }

    #[test]
    fn normalize_rejects_invalid_number() {
        let field = float_field(None);
        assert!(normalize_scalar_value(&field, "not-a-number").is_err());
    }
}
