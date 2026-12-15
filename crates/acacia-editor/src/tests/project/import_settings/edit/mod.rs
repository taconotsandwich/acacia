use super::*;

#[test]
fn nested_replacement_preserves_complete_settings() {
    let current = ImporterSettings::new([
        (
            "texture",
            acacia_binary::Value::Table(BTreeMap::from([
                ("max_size".to_string(), acacia_binary::Value::Integer(2048)),
                ("filter".to_string(), acacia_binary::Value::String("linear".to_string())),
            ])),
        ),
        ("mipmaps", acacia_binary::Value::Boolean(true)),
    ])
    .unwrap();

    let replaced = replace_setting(
        &current,
        &["texture".to_string(), "max_size".to_string()],
        acacia_binary::Value::Integer(1024),
        "/texture/max_size",
    )
    .unwrap();

    assert_eq!(
        replaced
            .get("texture")
            .and_then(acacia_binary::Value::as_table)
            .and_then(|texture| texture.get("max_size")),
        Some(&acacia_binary::Value::Integer(1024))
    );
    assert_eq!(
        replaced
            .get("texture")
            .and_then(acacia_binary::Value::as_table)
            .and_then(|texture| texture.get("filter"))
            .and_then(acacia_binary::Value::as_str),
        Some("linear")
    );
    assert_eq!(replaced.get("mipmaps"), Some(&acacia_binary::Value::Boolean(true)));
}

#[test]
fn nested_replacement_inserts_an_absent_optional_leaf() {
    let current = ImporterSettings::new([("material", acacia_binary::Value::Table(BTreeMap::new()))]).unwrap();

    let replaced = replace_setting(
        &current,
        &["material".to_string(), "mask_texture".to_string()],
        acacia_binary::Value::String("project://textures/mask.png".to_string()),
        "/material/mask_texture",
    )
    .unwrap();

    assert_eq!(
        replaced
            .get("material")
            .and_then(acacia_binary::Value::as_table)
            .and_then(|material| material.get("mask_texture"))
            .and_then(acacia_binary::Value::as_str),
        Some("project://textures/mask.png")
    );
}
