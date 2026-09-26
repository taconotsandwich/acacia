#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(any(feature = "authoring", all(test, feature = "std")), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct ComponentMetadata {
    #[serde(default = "metadata_enabled_default")]
    pub enabled: bool,
}

fn metadata_enabled_default() -> bool { true }

impl Default for ComponentMetadata {
    fn default() -> Self { Self { enabled: true } }
}

impl ComponentMetadata {
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    fn is_default(&self) -> bool { self.enabled }
}

pub fn component_table_enabled(component: &acacia_binary::Table) -> bool {
    component
        .get(COMPONENT_METADATA_TABLE)
        .and_then(acacia_binary::Value::as_table)
        .and_then(|metadata| metadata.get(COMPONENT_ENABLED_FIELD))
        .and_then(acacia_binary::Value::as_bool)
        .unwrap_or(true)
}

pub fn validate_component_table_metadata(
    component: &acacia_binary::Table,
) -> Result<(), &'static str> {
    let Some(metadata) = component.get(COMPONENT_METADATA_TABLE) else {
        return Ok(());
    };
    let Some(metadata) = metadata.as_table() else {
        return Err("reserved __acacia metadata must be a table");
    };
    if metadata
        .get(COMPONENT_ENABLED_FIELD)
        .is_some_and(|enabled| enabled.as_bool().is_none())
    {
        return Err("reserved __acacia.enabled metadata must be a boolean");
    }
    Ok(())
}

pub fn set_component_table_enabled(component: &mut acacia_binary::Table, enabled: bool) {
    if enabled {
        if let Some(metadata) = component.get_mut(COMPONENT_METADATA_TABLE) {
            let Some(metadata) = metadata.as_table_mut() else {
                component.remove(COMPONENT_METADATA_TABLE);
                return;
            };
            metadata.remove(COMPONENT_ENABLED_FIELD);
        }
        if component
            .get(COMPONENT_METADATA_TABLE)
            .and_then(acacia_binary::Value::as_table)
            .is_some_and(acacia_binary::Table::is_empty)
        {
            component.remove(COMPONENT_METADATA_TABLE);
        }
        return;
    }

    let metadata = component
        .entry(COMPONENT_METADATA_TABLE.to_string())
        .or_insert_with(|| acacia_binary::Value::Table(acacia_binary::Table::new()));
    if metadata.as_table().is_none() {
        *metadata = acacia_binary::Value::Table(acacia_binary::Table::new());
    }
    let Some(metadata) = metadata.as_table_mut() else {
        return;
    };
    metadata.insert(
        COMPONENT_ENABLED_FIELD.to_string(),
        acacia_binary::Value::Boolean(false),
    );
}

pub fn component_fields_without_metadata(component: &acacia_binary::Table) -> acacia_binary::Table {
    let mut fields = component.clone();
    fields.remove(COMPONENT_METADATA_TABLE);
    fields
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/file/scripts/mod.rs"]
mod tests;
