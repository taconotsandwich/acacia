use acacia_core::{AssetId, Color};
use acacia_value::Value;

use super::*;

#[test]
fn descriptor_parses_schema_typed_property_values() {
    let descriptor: MaterialInstanceDescriptor = toml::from_str(
        &r#"
schema = {schema}
shader = "11111111-1111-1111-1111-111111111111"

[properties]
tint = { color = { r = 1.0, g = 0.5, b = 0.25, a = 1.0 } }
rim_width = { int = 2 }
enabled = { bool = true }
albedo_texture = { asset = "22222222-2222-2222-2222-222222222222" }
"#
        .replace("{schema}", &MATERIAL_INSTANCE_SCHEMA.to_string()),
    )
    .unwrap();

    assert_eq!(descriptor.schema, MATERIAL_INSTANCE_SCHEMA);
    assert_eq!(
        descriptor.properties["tint"],
        Value::Color(Color::new(1.0, 0.5, 0.25, 1.0))
    );
    assert_eq!(descriptor.properties["rim_width"], Value::Int(2));
    assert_eq!(descriptor.properties["enabled"], Value::Bool(true));
    assert_eq!(
        descriptor.properties["albedo_texture"],
        Value::Asset("22222222-2222-2222-2222-222222222222".parse::<AssetId>().unwrap())
    );
}

#[test]
fn surface_state_defaults_to_opaque_and_single_sided() {
    let state: crate::material::MaterialSurfaceState = toml::from_str("").unwrap();
    assert_eq!(state, crate::material::MaterialSurfaceState::default());
    let state: crate::material::MaterialSurfaceState =
        toml::from_str("double_sided = true\n[alpha_mode]\nkind = 'cutoff'\nvalue = 0.25").unwrap();
    assert_eq!(state.alpha_mode, acacia_core::AlphaMode::Cutoff(0.25));
    assert!(state.double_sided);
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(
            crate::material::MaterialSurfaceState {
                alpha_mode: acacia_core::AlphaMode::Cutoff(value),
                double_sided: false
            }
            .validate()
            .is_err()
        );
    }
}
