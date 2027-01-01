#[cfg(any(feature = "authoring", test))]
use crate::settings::AuthoringSettingsProvider;
use crate::settings::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_ecs::{Resource, TagRegistry, Tags, World};
use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagSettings {
    tags: Vec<String>,
}
impl TagSettings {
    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    pub fn tags_mut(&mut self) -> &mut Vec<String> {
        &mut self.tags
    }

    pub fn set_tags(&mut self, tags: Vec<String>) {
        self.tags = tags;
    }

    pub fn with_tags(mut self, tags: Vec<String>) -> Self {
        self.tags = tags;
        self
    }
}
impl Resource for TagSettings {}

impl SettingsProvider for TagSettings {
    const KEY: &'static str = "tags";
    const TYPE_NAME: Option<&'static str> = Some("acacia.app.tagsettings");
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
        TagRegistry::new(&tags).map_err(|error| invalid(&error.to_string()))?;
        Ok(Self { tags })
    }
    fn prepare_apply(self, world: &World) -> Result<PreparedSettingsApply, SettingsError> {
        let old = world.get_resource::<TagRegistry>();
        let registry = old
            .as_deref()
            .cloned()
            .unwrap_or_default()
            .reconfigured(&self.tags)
            .map_err(|error| SettingsError::InvalidValue {
                field: "tags".to_string(),
                message: error.to_string(),
            })?;
        for entity in world.entities() {
            if let Some(tags) = world.get_component::<Tags>(entity)
                && tags.iter().any(|tag| registry.name(tag).is_none())
            {
                return Err(SettingsError::InvalidValue {
                    field: "tags".to_string(),
                    message: "cannot remove tags still used by live entities".to_string(),
                });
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
