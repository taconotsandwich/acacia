use acacia_api_desc::FieldType;
use acacia_editor::data_fields::DataFieldDescriptor;
use acacia_editor::package::BuiltinDataSchemaProvider;
use acacia_light3d::LightingBakeProfile;

const PROFILE: BuiltinDataSchemaProvider = BuiltinDataSchemaProvider {
    package: "acacia-rendering3d",
    type_header: "acacia.light3d.lightingbakeprofile",
    name: "LightingBakeProfileAsset",
    fields: profile_fields,
};

/// The settings a new bake profile starts with: the runtime's defaults.
fn profile_fields() -> Vec<DataFieldDescriptor> {
    let profile = LightingBakeProfile::default();
    [
        (
            "samples",
            FieldType::U32,
            toml::Value::Integer(i64::from(profile.samples)),
        ),
        (
            "bounces",
            FieldType::U32,
            toml::Value::Integer(i64::from(profile.bounces)),
        ),
        (
            "seed",
            FieldType::U64,
            toml::Value::Integer(profile.seed.try_into().expect("default seed fits TOML")),
        ),
        (
            "lightmap_texels_per_unit",
            FieldType::U32,
            toml::Value::Integer(i64::from(profile.lightmap_texels_per_unit)),
        ),
        (
            "lightmap_max_size",
            FieldType::U32,
            toml::Value::Integer(i64::from(profile.lightmap_max_size)),
        ),
        (
            "denoise_lightmaps",
            FieldType::Bool,
            toml::Value::Boolean(profile.denoise_lightmaps),
        ),
    ]
    .into_iter()
    .map(|(key, ty, default)| DataFieldDescriptor {
        key: key.to_string(),
        ty,
        default: Some(default),
    })
    .collect()
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(PROFILE);
}
