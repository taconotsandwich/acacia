use super::*;

#[test]
fn nested_replacement_preserves_complete_settings() {
    let current = ImporterSettings::new([
        (
            "texture",
            ImporterSettingValue::Table(BTreeMap::from([
                ("max_size".to_string(), ImporterSettingValue::Integer(2048)),
                (
                    "filter".to_string(),
                    ImporterSettingValue::String("linear".to_string()),
                ),
            ])),
        ),
        ("mipmaps", ImporterSettingValue::Boolean(true)),
    ])
    .unwrap();

    let replaced = replace_setting(
        &current,
        &["texture".to_string(), "max_size".to_string()],
        ImporterSettingValue::Integer(1024),
        "/texture/max_size",
    )
    .unwrap();

    assert_eq!(
        replaced
            .get("texture")
            .and_then(ImporterSettingValue::as_table)
            .and_then(|texture| texture.get("max_size")),
        Some(&ImporterSettingValue::Integer(1024))
    );
    assert_eq!(
        replaced
            .get("texture")
            .and_then(ImporterSettingValue::as_table)
            .and_then(|texture| texture.get("filter"))
            .and_then(ImporterSettingValue::as_str),
        Some("linear")
    );
    assert_eq!(
        replaced.get("mipmaps"),
        Some(&ImporterSettingValue::Boolean(true))
    );
}

#[test]
fn nested_replacement_inserts_an_absent_optional_leaf() {
    let current =
        ImporterSettings::new([("material", ImporterSettingValue::Table(BTreeMap::new()))])
            .unwrap();

    let replaced = replace_setting(
        &current,
        &["material".to_string(), "mask_texture".to_string()],
        ImporterSettingValue::String("project://textures/mask.png".to_string()),
        "/material/mask_texture",
    )
    .unwrap();

    assert_eq!(
        replaced
            .get("material")
            .and_then(ImporterSettingValue::as_table)
            .and_then(|material| material.get("mask_texture"))
            .and_then(ImporterSettingValue::as_str),
        Some("project://textures/mask.png")
    );
}
