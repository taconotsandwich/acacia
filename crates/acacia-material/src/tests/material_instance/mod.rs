use super::*;

#[test]
fn descriptor_parses_schema_typed_property_values() {
    let descriptor: MaterialInstanceDescriptor = toml::from_str(
        r#"
schema = 1
shader = "11111111-1111-1111-1111-111111111111"

[properties]
tint = [1.0, 0.5, 0.25, 1.0]
rim_width = 2
enabled = true
albedo_texture = "22222222-2222-2222-2222-222222222222"
"#,
    )
    .unwrap();

    assert_eq!(descriptor.schema, MATERIAL_INSTANCE_SCHEMA);
    assert!(matches!(
        descriptor.properties["tint"],
        MaterialPropertyValue::Vector(_)
    ));
    assert_eq!(
        descriptor.properties["rim_width"],
        MaterialPropertyValue::Integer(2)
    );
    assert_eq!(
        descriptor.properties["enabled"],
        MaterialPropertyValue::Bool(true)
    );
    assert!(matches!(
        descriptor.properties["albedo_texture"],
        MaterialPropertyValue::Texture2d(_)
    ));
}
