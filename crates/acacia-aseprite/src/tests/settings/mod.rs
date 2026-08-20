use super::*;

fn settings(
    pixels_per_unit: f64,
    atlas_padding: i64,
    filter: &str,
    wrap: &str,
    generate_mips: bool,
    premultiply: bool,
    color_space: &str,
) -> ImporterSettings {
    ImporterSettings::new([
        (
            "pixels_per_unit",
            ImporterSettingValue::Float(pixels_per_unit),
        ),
        (
            "atlas_padding",
            ImporterSettingValue::Integer(atlas_padding),
        ),
        ("filter", ImporterSettingValue::String(filter.to_string())),
        ("wrap", ImporterSettingValue::String(wrap.to_string())),
        (
            "generate_mips",
            ImporterSettingValue::Boolean(generate_mips),
        ),
        ("premultiply", ImporterSettingValue::Boolean(premultiply)),
        (
            "color_space",
            ImporterSettingValue::String(color_space.to_string()),
        ),
    ])
    .expect("valid Aseprite settings")
}

#[test]
fn complete_settings_decode_to_the_runtime_shape() {
    let decoded = AsepriteImportSettings::decode(
        &settings(48.0, 3, "linear", "repeat", false, false, "linear"),
        Path::new("assets/hero.aseprite"),
    )
    .unwrap();

    assert_eq!(
        decoded,
        AsepriteImportSettings {
            pixels_per_unit: 48.0,
            atlas_padding: 3,
            filter: TextureFilter::Linear,
            wrap: TextureWrap::Repeat,
            generate_mips: false,
            premultiply: false,
            color_space: TextureColorSpace::Linear,
        }
    );
}

#[test]
fn catalog_defaults_decode_to_the_runtime_shape() {
    let schema = aseprite_import_settings_schema();
    let defaults = schema.defaults();
    let decoded =
        AsepriteImportSettings::decode(&defaults, Path::new("assets/hero.aseprite")).unwrap();

    schema.validate(&defaults).unwrap();
    assert_eq!(
        decoded,
        AsepriteImportSettings {
            pixels_per_unit: 100.0,
            atlas_padding: 1,
            filter: TextureFilter::Nearest,
            wrap: TextureWrap::Clamp,
            generate_mips: true,
            premultiply: true,
            color_space: TextureColorSpace::Srgb,
        }
    );
}
