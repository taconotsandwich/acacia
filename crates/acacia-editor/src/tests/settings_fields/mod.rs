use super::*;

fn float_field(range: Option<SettingsRange>) -> SettingsFieldDef {
    SettingsFieldDef {
        key: "f".to_string(),
        label: "F".to_string(),
        field_type: SettingsFieldType::Float,
        tooltip: None,
        range,
        variants: None,
    }
}

#[test]
fn indexed_csv_len_known_and_unknown() {
    assert_eq!(indexed_csv_len("render_layers", "layer_names"), Some(32));
    assert_eq!(indexed_csv_len("render_layers", "other"), None);
    assert_eq!(indexed_csv_len("player", "layer_names"), None);
}

#[test]
fn an_indexed_key_is_a_field_path() {
    let key = indexed_field_key("layer_names", 7);
    assert_eq!(key, "layer_names[7]");
    assert_eq!(
        acacia_editor_protocol::field_path::parse_field_path(&key),
        Some(vec![
            acacia_editor_protocol::field_path::FieldPathSeg::Key("layer_names".to_string()),
            acacia_editor_protocol::field_path::FieldPathSeg::Index(7),
        ])
    );
}

#[test]
fn qualified_key_round_trip() {
    let key = qualified_field_key("player", "default_width");
    assert_eq!(key, "player/default_width");
    assert_eq!(parse_qualified_field_key(&key), Some(("player", "default_width")));
    // The field side keeps its index suffix for the indexed-CSV write path.
    assert_eq!(
        parse_qualified_field_key("render_layers/layer_names[3]"),
        Some(("render_layers", "layer_names[3]"))
    );
    assert_eq!(parse_qualified_field_key("noslash"), None);
    assert_eq!(parse_qualified_field_key("/empty"), None);
    assert_eq!(parse_qualified_field_key("empty/"), None);
}

#[test]
fn clamp_applies_range() {
    let range = SettingsRange { min: 0.0, max: 1.0 };
    assert_eq!(clamp_to_range(2.0, &range), 1.0);
    assert_eq!(clamp_to_range(-1.0, &range), 0.0);
    assert_eq!(clamp_to_range(0.5, &range), 0.5);
}

#[test]
fn normalize_float_clamps_to_range() {
    let field = float_field(Some(SettingsRange { min: 0.0, max: 1.0 }));
    assert_eq!(
        normalize_scalar_value(&field, "5").unwrap(),
        acacia_binary::Value::Float(1.0)
    );
}

#[test]
fn normalize_rejects_invalid_number() {
    let field = float_field(None);
    assert!(normalize_scalar_value(&field, "not-a-number").is_err());
}
