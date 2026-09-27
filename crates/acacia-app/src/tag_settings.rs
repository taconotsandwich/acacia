#[cfg(any(feature = "authoring", test))]
use crate::settings::AuthoringSettingsProvider;
use crate::settings::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_ecs::{IncludeInactive, Resource, TagRegistry, Tags, World};
use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagSettings {
    pub tags: Vec<String>,
}
impl Resource for TagSettings {}

impl SettingsProvider for TagSettings {
    const KEY: &'static str = "tags";
    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let Some(value) = table.get("tags") else {
            return Ok(Self::default());
        };
        let invalid = |message: &str| SettingsError::InvalidValue {
            field: "tags".to_string(),
            message: message.to_string(),
        };
        let tags = value
            .as_array()
            .ok_or_else(|| invalid("expected an array of tag names"))?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(ToString::to_string)
                    .ok_or_else(|| invalid("expected a tag name"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        TagRegistry::new(&tags).map_err(|message| invalid(&message))?;
        Ok(Self { tags })
    }
    fn prepare_apply(self, world: &World) -> Result<PreparedSettingsApply, SettingsError> {
        let old = world.get_resource::<TagRegistry>();
        let registry = old
            .as_deref()
            .cloned()
            .unwrap_or_default()
            .reconfigured(&self.tags)
            .map_err(|message| SettingsError::InvalidValue {
                field: "tags".to_string(),
                message,
            })?;
        for entity in world.entities(IncludeInactive) {
            if let Some(tags) = world.get_component::<Tags>(entity) {
                if tags.iter().any(|tag| registry.name(tag).is_none()) {
                    return Err(SettingsError::InvalidValue {
                        field: "tags".to_string(),
                        message: "cannot remove tags still used by live entities".to_string(),
                    });
                }
            }
        }
        Ok(Box::new(move |world| {
            world.insert_resource(registry);
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for TagSettings {
    const DISPLAY_NAME: &'static str = "Tags";
    fn schema() -> crate::settings::SettingsSchema {
        use crate::settings::*;
        SettingsSchema {
            sections: alloc::vec![SettingsSection {
                title: "Tags".to_string(),
                fields: alloc::vec![SettingsFieldDef {
                    key: "tags".to_string(),
                    label: "Tag".to_string(),
                    field_type: SettingsFieldType::String,
                    tooltip: Some("Register dot-separated gameplay tags.".to_string()),
                    range: None,
                    variants: None,
                }]
            }],
        }
    }

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        let mut table = Table::new();
        table.insert(
            "tags".to_string(),
            Value::Array(self.tags.iter().cloned().map(Value::String).collect()),
        );
        Ok(table)
    }
}

#[cfg(test)]
#[path = "tests/tag_settings.rs"]
mod tests;
