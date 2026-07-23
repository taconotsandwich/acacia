pub fn script_table_enabled(script: &acacia_binary::Table) -> bool {
    script
        .get(SCRIPT_METADATA_TABLE)
        .and_then(acacia_binary::Value::as_table)
        .and_then(|metadata| metadata.get(SCRIPT_ENABLED_FIELD))
        .and_then(acacia_binary::Value::as_bool)
        .unwrap_or(true)
}

pub(crate) fn validate_script_table_metadata(
    script: &acacia_binary::Table,
) -> Result<(), &'static str> {
    let Some(metadata) = script.get(SCRIPT_METADATA_TABLE) else {
        return Ok(());
    };
    let Some(metadata) = metadata.as_table() else {
        return Err("reserved __acacia metadata must be a table");
    };
    if metadata
        .get(SCRIPT_ENABLED_FIELD)
        .is_some_and(|enabled| enabled.as_bool().is_none())
    {
        return Err("reserved __acacia.enabled metadata must be a boolean");
    }
    Ok(())
}

#[cfg(any(feature = "authoring", test))]
pub fn set_script_table_enabled(script: &mut acacia_binary::Table, enabled: bool) {
    if enabled {
        if let Some(metadata) = script.get_mut(SCRIPT_METADATA_TABLE) {
            let Some(metadata) = metadata.as_table_mut() else {
                script.remove(SCRIPT_METADATA_TABLE);
                return;
            };
            metadata.remove(SCRIPT_ENABLED_FIELD);
        }
        if script
            .get(SCRIPT_METADATA_TABLE)
            .and_then(acacia_binary::Value::as_table)
            .is_some_and(acacia_binary::Table::is_empty)
        {
            script.remove(SCRIPT_METADATA_TABLE);
        }
        return;
    }

    let metadata = script
        .entry(SCRIPT_METADATA_TABLE.to_string())
        .or_insert_with(|| acacia_binary::Value::Table(acacia_binary::Table::new()));
    if metadata.as_table().is_none() {
        *metadata = acacia_binary::Value::Table(acacia_binary::Table::new());
    }
    let Some(metadata) = metadata.as_table_mut() else {
        return;
    };
    metadata.insert(
        SCRIPT_ENABLED_FIELD.to_string(),
        acacia_binary::Value::Boolean(false),
    );
}

pub fn script_fields_without_metadata(script: &acacia_binary::Table) -> acacia_binary::Table {
    let mut fields = script.clone();
    fields.remove(SCRIPT_METADATA_TABLE);
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_setter_replaces_malformed_reserved_metadata() {
        let mut script = acacia_binary::Table::new();
        script.insert(
            SCRIPT_METADATA_TABLE.to_string(),
            acacia_binary::Value::Integer(7),
        );

        set_script_table_enabled(&mut script, false);

        assert!(!script_table_enabled(&script));
        assert!(validate_script_table_metadata(&script).is_ok());
    }

    #[test]
    fn enabling_removes_malformed_reserved_metadata_without_panicking() {
        let mut script = acacia_binary::Table::new();
        script.insert(
            SCRIPT_METADATA_TABLE.to_string(),
            acacia_binary::Value::Integer(7),
        );

        set_script_table_enabled(&mut script, true);

        assert!(!script.contains_key(SCRIPT_METADATA_TABLE));
        assert!(validate_script_table_metadata(&script).is_ok());
    }
}
