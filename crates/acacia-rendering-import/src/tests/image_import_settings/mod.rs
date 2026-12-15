use super::*;

#[test]
fn image_defaults_select_plain_texture_and_cover_every_kind() {
    let schema = image_import_settings_schema();
    let defaults = schema.defaults();

    schema.validate(&defaults).unwrap();
    assert_eq!(defaults.get("asset_kind"), Some(&string("texture")));
    assert!(matches!(
        defaults.get("texture"),
        Some(acacia_binary::Value::Table(texture))
            if texture.get("compression") == Some(&string("auto"))
    ));
    assert!(matches!(
        defaults.get("sprite"),
        Some(acacia_binary::Value::Table(sprite))
            if sprite.get("mode") == Some(&string("single"))
    ));
    assert!(matches!(
        defaults.get("terrain"),
        Some(acacia_binary::Value::Table(terrain))
            if terrain.get("resolution") == Some(&acacia_binary::Value::Integer(513))
    ));
}

#[test]
fn sprite_integer_boundaries_decode_as_complete_settings() {
    let defaults = image_import_settings_schema().defaults();
    let mut root = defaults.values().clone();
    let sprite = root
        .get_mut("sprite")
        .and_then(acacia_binary::Value::as_table_mut)
        .expect("sprite settings table");
    sprite.insert("mode".to_string(), string("manual"));
    let grid = sprite
        .get_mut("grid")
        .and_then(acacia_binary::Value::as_table_mut)
        .expect("grid settings table");
    grid.insert("cell_size".to_string(), integers(&[i64::from(MAX_SPRITE_DIMENSION), 1]));
    grid.insert(
        "padding".to_string(),
        acacia_binary::Value::Integer(i64::from(MAX_SPRITE_DIMENSION)),
    );
    grid.insert(
        "offset".to_string(),
        integers(&[i64::from(MAX_SPRITE_DIMENSION), i64::from(MAX_SPRITE_DIMENSION)]),
    );
    let polygon = sprite
        .get_mut("polygon")
        .and_then(acacia_binary::Value::as_table_mut)
        .expect("polygon settings table");
    polygon.insert(
        "sides".to_string(),
        acacia_binary::Value::Integer(i64::from(MAX_POLYGON_VERTICES)),
    );
    sprite.insert(
        "frames".to_string(),
        acacia_binary::Value::Array(vec![table([
            ("id", string("edge")),
            ("name", string("edge")),
            (
                "rect",
                integers(&[
                    i64::from(MAX_SPRITE_DIMENSION - 1),
                    i64::from(MAX_SPRITE_DIMENSION - 1),
                    1,
                    1,
                ]),
            ),
            ("pivot", floats(&[0.5, 0.5])),
            ("border", floats(&[0.0, 0.0, 0.0, 0.0])),
            ("outline", acacia_binary::Value::Array(Vec::new())),
            ("physics", acacia_binary::Value::Array(Vec::new())),
        ])]),
    );

    let decoded = decode_image_import_settings(&ImporterSettings::new(root).expect("boundary settings"))
        .expect("decode boundary settings");

    assert_eq!(
        decoded.sprite.frames[0].rect,
        [MAX_SPRITE_DIMENSION - 1, MAX_SPRITE_DIMENSION - 1, 1, 1]
    );
    assert_eq!(decoded.sprite.polygon.sides, MAX_POLYGON_VERTICES);
}
