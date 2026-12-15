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
//! * [`SettingsPage`] — a page a plugin declares for the settings window.
//! * the mapping from a [`SettingsFieldType`] onto an inspector widget kind.
//! * the small set of *fixed-size CSV array* fields whose single schema field is
//!   expanded into one indexed inspector row per slot (currently only the 32
//!   layer-name slots of the `layers` category's `layer_names` field).

use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema, SettingsScope};

/// One settings category the inspector can target: its TOML file stem
/// (`key` -> `settings/<scope>/<key>.acaciadata`), the human label shown as the
/// inspector section group, the schema describing its fields, and the provider
/// defaults used when an authored key is absent.
///
/// The shell supplies a `Vec<SettingsCategory>` to the [`EditorSession`] at
/// construction; editor-core keeps the list verbatim and renders one inspector
/// section per category.
///
/// [`EditorSession`]: crate::session::EditorSession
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
    /// Provider default values used to resolve effective values for unset keys.
    pub defaults: acacia_binary::Table,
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
            defaults: acacia_binary::Table::new(),
            type_name: None,
        }
    }

    pub fn with_scope(mut self, scope: SettingsScope) -> Self {
        self.scope = scope;
        self
    }

    pub fn with_defaults(mut self, defaults: acacia_binary::Table) -> Self {
        self.defaults = defaults;
        self
    }

    pub fn with_type_name(mut self, type_name: impl Into<String>) -> Self {
        self.type_name = Some(type_name.into());
        self
    }
}

/// A page a plugin declares for the settings window. The window lists it under
/// its slash-separated `path`, and its search matches the path and `keywords`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsPage {
    pub path: String,
    /// Where the page's values are stored: [`SettingsScope::Project`] or
    /// [`SettingsScope::User`].
    pub scope: SettingsScope,
    pub keywords: Vec<String>,
}

impl SettingsPage {
    /// The page's inspector section fold key, apart from every category's.
    pub fn fold_key(&self) -> String {
        format!("settings-page:{}", self.path)
    }

    /// Whether the settings search `query` finds the page: in its path or
    /// one of its keywords, ignoring case.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        std::iter::once(&self.path)
            .chain(&self.keywords)
            .any(|text| text.to_lowercase().contains(&query))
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
const INDEXED_CSV_FIELDS: &[IndexedCsvField] = &[
    IndexedCsvField {
        category_key: "render_layers",
        field_key: "layer_names",
        len: 32,
    },
    IndexedCsvField {
        category_key: "collision",
        field_key: "layer_names",
        len: 32,
    },
    IndexedCsvField {
        category_key: "zone_layers",
        field_key: "layer_names",
        len: 32,
    },
];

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
/// `crate::state::editor_kind_for_field` for the settings field vocabulary:
/// every settings field type is inline-editable. Numeric fields (`Int`/`Float`)
/// surface as `"text"` widgets, the same convention component numeric fields use.
pub fn editor_kind_for_settings_field(
    field_type: &SettingsFieldType,
    variants: &Option<Vec<String>>,
) -> (&'static str, Vec<String>, bool) {
    match field_type {
        SettingsFieldType::Bool => ("bool", Vec::new(), true),
        SettingsFieldType::Enum => ("enum", variants.clone().unwrap_or_default(), true),
        SettingsFieldType::Int | SettingsFieldType::Float | SettingsFieldType::String => ("text", Vec::new(), true),
        SettingsFieldType::Vec2 => ("vec2", Vec::new(), true),
        SettingsFieldType::Vec3 => ("vec3", Vec::new(), true),
        SettingsFieldType::AssetRef { .. } => ("asset", Vec::new(), true),
        SettingsFieldType::List { .. } | SettingsFieldType::Record { .. } => ("none", Vec::new(), false),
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
/// index suffix, the field path's index.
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

/// Clamp a parsed numeric `value` into `range` (inclusive). Non-finite inputs are
/// left untouched; the caller validates those separately.
pub fn clamp_to_range(value: f64, range: &SettingsRange) -> f64 {
    if !value.is_finite() {
        return value;
    }
    value.clamp(range.min, range.max)
}

/// Whether a new element leaves `field` out and a blank edit removes it. Empty
/// `variants` is how a schema says so: [`SettingsFieldDef`] has no flag for it,
/// and nothing reads the variants of a field that is not an enum.
pub fn is_optional_settings_field(field: &SettingsFieldDef) -> bool {
    field.variants.as_ref().is_some_and(Vec::is_empty)
}

/// The value that removes the key it is set at. `acacia_binary::Value` has no
/// null, and no parser makes an empty datetime, so nothing read can equal it.
pub(crate) fn absent_settings_value() -> acacia_binary::Value {
    acacia_binary::Value::Datetime(String::new())
}

/// Failure normalizing an edited settings field value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingsValueError {
    #[error("expected 'true' or 'false', got '{value}'")]
    InvalidBool { value: String },
    #[error("invalid integer: {0}")]
    InvalidInt(#[from] std::num::ParseIntError),
    #[error("invalid number: {0}")]
    InvalidFloat(#[from] std::num::ParseFloatError),
    #[error("invalid number '{value}': {source}")]
    InvalidListFloat {
        value: String,
        #[source]
        source: std::num::ParseFloatError,
    },
    #[error("number must be finite, got '{value}'")]
    NonFiniteFloat { value: String },
    #[error("expected {expected} comma-separated numbers, got {actual}")]
    WrongFloatListLength { expected: usize, actual: usize },
    #[error("a list changes through its elements")]
    ListEditedAsScalar,
    #[error("a record changes through its fields")]
    RecordEditedAsScalar,
}

/// Validate and normalize a scalar `value` for `field`, applying the field type's
/// parse rules and the optional [`SettingsRange`] clamp. Returns the value to
/// write into the TOML document, or an error on a parse failure.
/// Bool/enum/string fields pass through (enum membership is *not* enforced here);
/// only numeric fields parse and clamp. An empty value removes an enum or an
/// optional field. Lists and records change through their elements and fields,
/// but `[]` empties a list and `{}` gives a record its defaults.
pub fn normalize_scalar_value(
    field: &SettingsFieldDef,
    value: &str,
) -> Result<acacia_binary::Value, SettingsValueError> {
    let trimmed = value.trim();
    if trimmed.is_empty() && (is_optional_settings_field(field) || field.field_type == SettingsFieldType::Enum) {
        return Ok(absent_settings_value());
    }
    match field.field_type {
        SettingsFieldType::Bool => {
            let parsed: bool = trimmed.parse().map_err(|_| SettingsValueError::InvalidBool {
                value: trimmed.to_owned(),
            })?;
            Ok(acacia_binary::Value::Boolean(parsed))
        }
        SettingsFieldType::Int => {
            let parsed: i64 = trimmed.parse()?;
            let clamped = match &field.range {
                Some(range) => clamp_to_range(parsed as f64, range).round() as i64,
                None => parsed,
            };
            Ok(acacia_binary::Value::Integer(clamped))
        }
        SettingsFieldType::Float => {
            let parsed: f64 = trimmed.parse()?;
            if !parsed.is_finite() {
                return Err(SettingsValueError::NonFiniteFloat {
                    value: trimmed.to_owned(),
                });
            }
            let clamped = match &field.range {
                Some(range) => clamp_to_range(parsed, range),
                None => parsed,
            };
            Ok(acacia_binary::Value::Float(clamped))
        }
        SettingsFieldType::Enum | SettingsFieldType::String | SettingsFieldType::AssetRef { .. } => {
            Ok(acacia_binary::Value::String(trimmed.to_string()))
        }
        SettingsFieldType::Vec2 => Ok(float_array(parse_float_list(trimmed, 2)?)),
        SettingsFieldType::Vec3 => Ok(float_array(parse_float_list(trimmed, 3)?)),
        SettingsFieldType::List { .. } if trimmed == "[]" => Ok(acacia_binary::Value::Array(Vec::new())),
        SettingsFieldType::List { .. } => Err(SettingsValueError::ListEditedAsScalar),
        SettingsFieldType::Record { .. } if trimmed == "{}" => Ok(default_settings_value(field)),
        SettingsFieldType::Record { .. } => Err(SettingsValueError::RecordEditedAsScalar),
    }
}

/// The field a settings `path` below `field`, such as `[2].volume_db` below a
/// list of records, names: a list's element or a record's field.
pub(crate) fn settings_field_at<'a>(
    mut field: &'a SettingsFieldDef,
    segments: &[acacia_editor_protocol::field_path::FieldPathSeg],
) -> Option<&'a SettingsFieldDef> {
    for segment in segments {
        field = match (&field.field_type, segment) {
            (SettingsFieldType::List { element }, acacia_editor_protocol::field_path::FieldPathSeg::Index(_)) => {
                element
            }
            (SettingsFieldType::Record { fields }, acacia_editor_protocol::field_path::FieldPathSeg::Key(key)) => {
                fields.iter().find(|field| &field.key == key)?
            }
            _ => return None,
        };
    }
    Some(field)
}

/// The value a new element of the settings `field` starts with: a record leaves
/// out its optional fields.
pub(crate) fn default_settings_value(field: &SettingsFieldDef) -> acacia_binary::Value {
    match &field.field_type {
        SettingsFieldType::Bool => acacia_binary::Value::Boolean(false),
        SettingsFieldType::Int => acacia_binary::Value::Integer(
            field
                .range
                .as_ref()
                .map_or(0, |range| clamp_to_range(0.0, range).round() as i64),
        ),
        SettingsFieldType::Float => {
            acacia_binary::Value::Float(field.range.as_ref().map_or(0.0, |range| clamp_to_range(0.0, range)))
        }
        SettingsFieldType::String | SettingsFieldType::AssetRef { .. } => acacia_binary::Value::String(String::new()),
        SettingsFieldType::Enum => acacia_binary::Value::String(
            field
                .variants
                .as_ref()
                .and_then(|variants| variants.first().cloned())
                .unwrap_or_default(),
        ),
        SettingsFieldType::Vec2 => float_array(vec![0.0; 2]),
        SettingsFieldType::Vec3 => float_array(vec![0.0; 3]),
        SettingsFieldType::List { .. } => acacia_binary::Value::Array(Vec::new()),
        SettingsFieldType::Record { fields } => acacia_binary::Value::Table(
            fields
                .iter()
                .filter(|field| !is_optional_settings_field(field))
                .map(|field| (field.key.clone(), default_settings_value(field)))
                .collect(),
        ),
    }
}

fn float_array(values: Vec<f64>) -> acacia_binary::Value {
    acacia_binary::Value::Array(values.into_iter().map(acacia_binary::Value::Float).collect())
}

fn parse_float_list(value: &str, expected: usize) -> Result<Vec<f64>, SettingsValueError> {
    let parts: Vec<&str> = value.split([',', ' ']).filter(|part| !part.is_empty()).collect();
    if parts.len() != expected {
        return Err(SettingsValueError::WrongFloatListLength {
            expected,
            actual: parts.len(),
        });
    }
    let mut out = Vec::with_capacity(expected);
    for part in parts {
        let parsed: f64 = part
            .trim()
            .parse()
            .map_err(|source| SettingsValueError::InvalidListFloat {
                value: part.to_owned(),
                source,
            })?;
        if !parsed.is_finite() {
            return Err(SettingsValueError::NonFiniteFloat { value: part.to_owned() });
        }
        out.push(parsed);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "tests/settings_fields/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/settings_fields/optional_field.rs"]
mod optional_field_tests;
