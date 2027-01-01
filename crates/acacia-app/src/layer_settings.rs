#[cfg(any(feature = "authoring", test))]
use crate::settings::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection,
};
use crate::settings::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::layers::{PhysicsLayerNames, RenderLayerNames, ZoneLayerNames};
use acacia_ecs::{CollisionFilter, Resource, World};
use alloc::{
    boxed::Box,
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};

const DEFAULT_NAMES: &str = "Default,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,,";
fn invalid(field: &str, message: impl ToString) -> SettingsError {
    SettingsError::InvalidValue {
        field: field.to_string(),
        message: message.to_string(),
    }
}
fn layer_names(table: &Table) -> Result<String, SettingsError> {
    let raw = match table.get("layer_names") {
        None => DEFAULT_NAMES,
        Some(value) => value
            .as_str()
            .ok_or_else(|| invalid("layer_names", "expected a string"))?,
    };
    let mut names: Vec<_> = raw.split(',').map(str::trim).collect();
    if names.len() > 32 {
        return Err(invalid("layer_names", "expected at most 32 names"));
    }
    if names.first().is_none_or(|name| name.is_empty()) {
        return Err(invalid("layer_names", "layer 0 must have a name"));
    }
    let mut used = alloc::collections::BTreeSet::new();
    for name in names.iter().filter(|name| !name.is_empty()) {
        if !used.insert(*name) {
            return Err(invalid("layer_names", format!("duplicate layer name '{name}'")));
        }
    }
    names.resize(32, "");
    Ok(names.join(","))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderLayerSettings {
    layer_names: String,
}
impl RenderLayerSettings {
    pub fn layer_names(&self) -> &str {
        &self.layer_names
    }

    pub fn set_layer_names(&mut self, layer_names: impl Into<String>) {
        self.layer_names = layer_names.into();
    }

    pub fn with_layer_names(mut self, layer_names: impl Into<String>) -> Self {
        self.layer_names = layer_names.into();
        self
    }
}
impl Default for RenderLayerSettings {
    fn default() -> Self {
        Self {
            layer_names: DEFAULT_NAMES.to_string(),
        }
    }
}
impl Resource for RenderLayerSettings {}
impl SettingsProvider for RenderLayerSettings {
    const KEY: &'static str = "render_layers";
    const TYPE_NAME: Option<&'static str> = Some("acacia.app.renderlayersettings");
    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        Ok(Self {
            layer_names: layer_names(table)?,
        })
    }
    fn prepare_apply(self, _: &World) -> Result<PreparedSettingsApply, SettingsError> {
        let names = RenderLayerNames::from_csv(&self.layer_names);
        Ok(Box::new(move |world| {
            world.insert_resource(names);
            world.insert_resource(self);
        }))
    }
}

/// Names for the zone layers, a domain of its own: render layers filter what
/// a camera draws and collision layers what collides, while zone layers
/// filter which zones an evaluation sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneLayerSettings {
    pub layer_names: String,
}
impl Default for ZoneLayerSettings {
    fn default() -> Self {
        Self {
            layer_names: DEFAULT_NAMES.to_string(),
        }
    }
}
impl Resource for ZoneLayerSettings {}
impl SettingsProvider for ZoneLayerSettings {
    const KEY: &'static str = "zone_layers";
    const TYPE_NAME: Option<&'static str> = None;
    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        Ok(Self {
            layer_names: layer_names(table)?,
        })
    }
    fn prepare_apply(self, _: &World) -> Result<PreparedSettingsApply, SettingsError> {
        let names = ZoneLayerNames::from_csv(&self.layer_names);
        Ok(Box::new(move |world| {
            world.insert_resource(names);
            world.insert_resource(self);
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollisionSettings {
    layer_names: String,
    presets: BTreeMap<String, CollisionFilter>,
}
impl CollisionSettings {
    pub fn layer_names(&self) -> &str {
        &self.layer_names
    }

    pub fn set_layer_names(&mut self, layer_names: impl Into<String>) {
        self.layer_names = layer_names.into();
    }

    pub fn with_layer_names(mut self, layer_names: impl Into<String>) -> Self {
        self.layer_names = layer_names.into();
        self
    }

    pub fn presets(&self) -> &BTreeMap<String, CollisionFilter> {
        &self.presets
    }

    pub fn presets_mut(&mut self) -> &mut BTreeMap<String, CollisionFilter> {
        &mut self.presets
    }

    pub fn set_presets(&mut self, presets: BTreeMap<String, CollisionFilter>) {
        self.presets = presets;
    }

    pub fn with_presets(mut self, presets: BTreeMap<String, CollisionFilter>) -> Self {
        self.presets = presets;
        self
    }
}
impl Default for CollisionSettings {
    fn default() -> Self {
        Self {
            layer_names: DEFAULT_NAMES.to_string(),
            presets: BTreeMap::new(),
        }
    }
}
impl Resource for CollisionSettings {}
impl SettingsProvider for CollisionSettings {
    const KEY: &'static str = "collision";
    const TYPE_NAME: Option<&'static str> = Some("acacia.app.collisionsettings");
    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let mut presets = BTreeMap::new();
        if let Some(value) = table.get("presets") {
            for (name, value) in value.as_table().ok_or_else(|| invalid("presets", "expected a table"))? {
                if name.trim().is_empty() || name != name.trim() || name == "Custom" {
                    return Err(invalid(
                        "presets",
                        "preset name must be nonempty, trimmed, and different from Custom",
                    ));
                }
                let fields = value
                    .as_table()
                    .ok_or_else(|| invalid("presets", "expected a filter table"))?;
                let read = |key| {
                    fields
                        .get(key)
                        .and_then(Value::as_integer)
                        .and_then(|value| u32::try_from(value).ok())
                        .ok_or_else(|| invalid("presets", format!("'{name}.{key}' must be a u32")))
                };
                presets.insert(
                    name.clone(),
                    CollisionFilter {
                        membership: read("membership")?,
                        mask: read("mask")?,
                    },
                );
            }
        }
        Ok(Self {
            layer_names: layer_names(table)?,
            presets,
        })
    }
    fn prepare_apply(self, _: &World) -> Result<PreparedSettingsApply, SettingsError> {
        let names = PhysicsLayerNames::from_csv(&self.layer_names);
        Ok(Box::new(move |world| {
            world.insert_resource(names);
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
fn names_schema(title: &str) -> SettingsSchema {
    SettingsSchema {
        sections: alloc::vec![SettingsSection {
            title: title.to_string(),
            fields: alloc::vec![SettingsFieldDef {
                key: "layer_names".to_string(),
                label: "Layer Names".to_string(),
                field_type: SettingsFieldType::String,
                tooltip: Some("Names for the 32 membership bits.".to_string()),
                range: None,
                variants: None,
            }]
        }],
    }
}
#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for RenderLayerSettings {
    const DISPLAY_NAME: &'static str = "Render Layers";
    fn schema() -> SettingsSchema {
        names_schema(Self::DISPLAY_NAME)
    }
    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        table.insert("layer_names".to_string(), Value::String(self.layer_names.clone()));
        Ok(table)
    }
}
#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for ZoneLayerSettings {
    const DISPLAY_NAME: &'static str = "Zone Layers";
    fn schema() -> SettingsSchema {
        names_schema(Self::DISPLAY_NAME)
    }
    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        table.insert("layer_names".to_string(), Value::String(self.layer_names.clone()));
        Ok(table)
    }
}
#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for CollisionSettings {
    const DISPLAY_NAME: &'static str = "Collision";
    fn schema() -> SettingsSchema {
        names_schema(Self::DISPLAY_NAME)
    }
    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        table.insert("layer_names".to_string(), Value::String(self.layer_names.clone()));
        let mut presets = Table::new();
        for (name, filter) in &self.presets {
            let mut fields = Table::new();
            fields.insert("membership".to_string(), Value::Integer(filter.membership.into()));
            fields.insert("mask".to_string(), Value::Integer(filter.mask.into()));
            presets.insert(name.clone(), Value::Table(fields));
        }
        table.insert("presets".to_string(), Value::Table(presets));
        Ok(table)
    }
}
#[cfg(test)]
#[path = "tests/layer_settings/mod.rs"]
mod tests;
