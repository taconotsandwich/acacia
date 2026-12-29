use acacia_editor::data_fields::builtin_engine_data_schema;

use super::LightingBakeProfile;

#[test]
fn a_new_bake_profile_starts_at_the_runtime_defaults() {
    crate::initialize_editor_registry();
    let profile = LightingBakeProfile::default();

    let schema = builtin_engine_data_schema("Acacia.Editor.LightingBakeProfileAsset")
        .expect("the 3D package declares the bake profile");

    assert_eq!(schema.name, "LightingBakeProfileAsset");
    let defaults: Vec<(&str, Option<&toml::Value>)> = schema
        .fields
        .iter()
        .map(|field| (field.key.as_str(), field.default.as_ref()))
        .collect();
    assert_eq!(
        defaults,
        [
            ("samples", Some(&toml::Value::Integer(i64::from(profile.samples)))),
            ("bounces", Some(&toml::Value::Integer(i64::from(profile.bounces)))),
            ("seed", Some(&toml::Value::Integer(profile.seed.try_into().unwrap()))),
            (
                "lightmap_texels_per_unit",
                Some(&toml::Value::Integer(i64::from(profile.lightmap_texels_per_unit)))
            ),
            (
                "lightmap_max_size",
                Some(&toml::Value::Integer(i64::from(profile.lightmap_max_size)))
            ),
            (
                "denoise_lightmaps",
                Some(&toml::Value::Boolean(profile.denoise_lightmaps))
            ),
        ]
    );
}

#[test]
fn bake_profile_schema_resolves_under_acacia_editor_and_not_acacia_engine() {
    crate::initialize_editor_registry();
    assert!(builtin_engine_data_schema("LightingBakeProfileAsset").is_some());
    assert!(builtin_engine_data_schema("Acacia.Editor.LightingBakeProfileAsset").is_some());
    assert!(builtin_engine_data_schema("Acacia.Engine.LightingBakeProfileAsset").is_none());
}
