//! Engine-wide rendering sort layers and project settings.

use std::collections::HashSet;

#[cfg(any(feature = "authoring", test))]
use acacia_app::{AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_ecs::{Resource, World};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

const MAX_SORT_LAYERS: usize = u8::MAX as usize + 1;

/// Project-wide ordered list of sort layer names. Index 0 maps to the first
/// name; renderers store a `sort_layer: u8` that indexes this table.
///
/// Default: `["Default", "UI"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortLayers(pub Vec<String>);

impl SortLayers {
    /// Return the project defaults.
    pub fn defaults() -> Self {
        Self(vec!["Default".to_string(), "UI".to_string()])
    }

    /// Look up the layer name for a given index. Returns `None` if the index
    /// is out of range.
    pub fn name(&self, index: u8) -> Option<&str> {
        self.0.get(index as usize).map(String::as_str)
    }

    /// Primary name -> index lookup. Returns `None` if `name` is not configured.
    pub fn index_of(&self, name: &str) -> Option<u8> {
        self.0.iter().position(|n| n == name).and_then(|i| u8::try_from(i).ok())
    }

    /// Name -> index lookup that returns an explicit error on miss.
    pub fn try_index_of(&self, name: &str) -> Result<u8, UnknownSortLayer> {
        self.index_of(name)
            .ok_or_else(|| UnknownSortLayer { name: name.to_string() })
    }

    /// Name -> index lookup with miss warning fallback to layer 0 (`Default`).
    pub fn lookup_or_warn(&self, name: &str) -> u8 {
        match self.index_of(name) {
            Some(i) => i,
            None => {
                tracing::error!(
                    layer = name,
                    "SortLayers::lookup_or_warn: unknown layer name; falling back to layer 0"
                );
                0
            }
        }
    }

    /// Number of configured layers.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Error returned by `SortLayers::try_index_of` when the requested name is
/// not in the configured layer list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownSortLayer {
    pub name: String,
}

impl std::fmt::Display for UnknownSortLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown sort layer {:?}", self.name)
    }
}

impl std::error::Error for UnknownSortLayer {}

impl Default for SortLayers {
    fn default() -> Self {
        Self::defaults()
    }
}

impl Resource for SortLayers {}

/// Project-wide ordered table of named sort layers (`settings/project/sort_layers.acaciadata`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct SortLayerSettings {
    pub(crate) layers: Vec<String>,
}

impl SortLayerSettings {
    pub fn new(layers: Vec<String>) -> Self {
        Self { layers }
    }

    pub fn layers(&self) -> &[String] {
        &self.layers
    }

    pub fn set_layers(&mut self, layers: Vec<String>) {
        self.layers = layers;
    }

    #[must_use]
    pub fn with_layers(mut self, layers: Vec<String>) -> Self {
        self.layers = layers;
        self
    }
}

impl Default for SortLayerSettings {
    fn default() -> Self {
        Self {
            layers: SortLayers::defaults().0,
        }
    }
}

impl Resource for SortLayerSettings {}

fn invalid(field: &str, message: impl Into<String>) -> SettingsError {
    SettingsError::InvalidValue {
        field: field.to_string(),
        message: message.into(),
    }
}

fn validate_layers(layers: &[String]) -> Result<(), SettingsError> {
    if layers.is_empty() {
        return Err(invalid("layers", "sort layer table must contain at least one layer"));
    }
    if layers.len() > MAX_SORT_LAYERS {
        return Err(invalid(
            "layers",
            format!("sort layer table cannot exceed {MAX_SORT_LAYERS} layers"),
        ));
    }
    let mut seen = HashSet::with_capacity(layers.len());
    for (index, layer) in layers.iter().enumerate() {
        let trimmed = layer.trim();
        if trimmed.is_empty() || trimmed != layer {
            return Err(invalid(
                "layers",
                format!("sort layer {index} must be non-empty without surrounding whitespace"),
            ));
        }
        if !seen.insert(trimmed) {
            return Err(invalid("layers", format!("duplicate sort layer '{trimmed}'")));
        }
    }
    Ok(())
}

impl SettingsProvider for SortLayerSettings {
    const KEY: &'static str = "sort_layers";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        if let Some(value) = table.get("type") {
            let asset_type = value.as_str().ok_or_else(|| invalid("type", "expected a string"))?;
            if asset_type != crate::engine::SORT_LAYER_SETTINGS_ASSET_TYPE {
                return Err(invalid(
                    "type",
                    format!("expected settings type 'SortLayerSettingsAsset', got '{asset_type}'"),
                ));
            }
        }
        let layers = match table.get("layers") {
            None => SortLayers::defaults().0,
            Some(value) => value
                .as_array()
                .ok_or_else(|| invalid("layers", "expected an array of sort layer names"))?
                .iter()
                .map(|entry| {
                    entry
                        .as_str()
                        .map(str::to_string)
                        .ok_or_else(|| invalid("layers", "sort layer entry must be a string"))
                })
                .collect::<Result<Vec<_>, _>>()?,
        };
        validate_layers(&layers)?;
        Ok(Self { layers })
    }

    fn prepare_apply(self, _world: &World) -> Result<PreparedSettingsApply, SettingsError> {
        validate_layers(&self.layers)?;
        let table = SortLayers(self.layers.clone());
        Ok(Box::new(move |world| {
            world.insert_resource(table);
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for SortLayerSettings {
    const DISPLAY_NAME: &'static str = "Sort Layers";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        validate_layers(&self.layers)?;
        let mut table = Table::new();
        table.insert(
            "type".to_string(),
            Value::String(crate::engine::SORT_LAYER_SETTINGS_ASSET_TYPE.to_string()),
        );
        table.insert(
            "layers".to_string(),
            Value::Array(self.layers.iter().cloned().map(Value::String).collect()),
        );
        Ok(table)
    }

    fn schema() -> SettingsSchema {
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Sort Layers".to_string(),
                fields: vec![SettingsFieldDef {
                    key: "layers".to_string(),
                    label: "Layers".to_string(),
                    field_type: SettingsFieldType::List {
                        element: Box::new(SettingsFieldDef {
                            key: String::new(),
                            label: "Layer".to_string(),
                            field_type: SettingsFieldType::String,
                            tooltip: Some("Ordered sort-layer name.".to_string()),
                            range: None,
                            variants: None,
                        }),
                    },
                    tooltip: Some("Engine-wide ordered sort layers shared by 2D and world UI.".to_string()),
                    range: None,
                    variants: None,
                }],
            }],
        }
    }
}

#[cfg(test)]
#[path = "tests/sort_layers/mod.rs"]
mod tests;
