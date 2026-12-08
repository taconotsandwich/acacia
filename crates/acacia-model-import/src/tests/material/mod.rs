use super::*;
use crate::document::{MaterialExt, MaterialSamplers, TextureSampler};
use acacia_core::{FilterMode, TextureWrapMode};

/// Decode a compiled material artifact the way every loader does. A
/// material the importer wrote as source text fails here, as it fails in
/// the runtime.
fn decode_artifact(bytes: &[u8]) -> acacia_binary::Table {
    let value =
        acacia_binary::binary_value::decode(bytes).expect("the material artifact is a baked acacia_binary value");
    match value {
        acacia_binary::Value::Table(table) => table,
        other => panic!("a material envelope decodes to a table, got {other:?}"),
    }
}

fn material_with_core(core: MaterialCore) -> ModelMaterial {
    ModelMaterial {
        base_color: acacia_core::Color::WHITE,
        alpha_mode: "opaque".to_string(),
        tiling: [1.0, 1.0],
        offset: [0.0, 0.0],
        core,
        textures: MaterialTextures::default(),
        ext: MaterialExt::default(),
    }
}

/// A material sub-asset carries one type name: it is the `type` header of
/// the `.acaciadata` envelope and the catalog type name the asset is
/// published under. The runtime hydrates materials by the catalog name and
/// the editor dispatches on the header, so a material whose two names
/// differ loads as neither and never reaches `MaterialStore`.
#[test]
fn catalog_type_name_is_the_envelope_type_header() {
    let cores = [
        MaterialCore::Pbr {
            metallic: 0.0,
            roughness: 0.5,
            emissive_color: [0.0, 0.0, 0.0],
        },
        MaterialCore::Unlit,
        MaterialCore::Stylized {
            shade_color: acacia_core::Color::new(0.5, 0.5, 0.5, 1.0),
            rim_color: acacia_core::Color::WHITE,
            outline_color: acacia_core::Color::BLACK,
            shadow_strength: 1.0,
            shadow_threshold: 0.5,
            shadow_softness: 0.1,
            matcap_strength: 0.0,
            rim_strength: 0.0,
            rim_width: 1.0,
            outline_width: 0.0,
        },
    ];

    for core in cores {
        let material = material_with_core(core);
        let pipeline = material.pipeline();
        let rendered = write_material(&material, &[]).expect("the material renders");
        let parsed = decode_artifact(&rendered.bytes);
        assert_eq!(
            parsed.get("type").and_then(|v| v.as_str()),
            Some(rendered.type_name),
            "{pipeline:?} publishes a catalog type name its envelope header does not match"
        );
    }
}

#[test]
fn writes_extensions_only_when_set_and_samplers_inline() {
    let texture_id = AssetId::new();
    let material = ModelMaterial {
        base_color: acacia_core::Color::new(0.8, 0.8, 0.8, 1.0),
        alpha_mode: "opaque".to_string(),
        tiling: [1.0, 1.0],
        offset: [0.0, 0.0],
        core: MaterialCore::Pbr {
            metallic: 0.0,
            roughness: 0.5,
            emissive_color: [0.0, 0.0, 0.0],
        },
        textures: MaterialTextures {
            albedo: Some(TextureBinding::Texture(0)),
            ..MaterialTextures::default()
        },
        ext: MaterialExt {
            ior: Some(1.45),
            clearcoat: Some(0.8),
            emissive_strength: Some(2.0),
            samplers: MaterialSamplers {
                base_color: Some(TextureSampler {
                    wrap_u: TextureWrapMode::Clamp,
                    wrap_v: TextureWrapMode::Mirror,
                    mag: FilterMode::Nearest,
                    min: FilterMode::Linear,
                    mip: FilterMode::Nearest,
                }),
                clearcoat: Some(TextureSampler {
                    wrap_u: TextureWrapMode::Mirror,
                    wrap_v: TextureWrapMode::Clamp,
                    mag: FilterMode::Linear,
                    min: FilterMode::Nearest,
                    mip: FilterMode::Linear,
                }),
                ..MaterialSamplers::default()
            },
            ..MaterialExt::default()
        },
    };

    let rendered = write_material(&material, &[Some(texture_id)]).expect("the material renders");
    assert_eq!(rendered.type_name, "acacia.material.pbrmaterial");
    assert_eq!(rendered.extension, "acaciadata");
    assert_eq!(rendered.dependencies, vec![texture_id]);

    let parsed = decode_artifact(&rendered.bytes);
    assert_eq!(
        parsed.get("type").and_then(|v| v.as_str()),
        Some("acacia.material.pbrmaterial")
    );
    assert_eq!(
        parsed.get("albedo_texture").and_then(|v| v.as_str()),
        Some(texture_id.to_string().as_str())
    );
    assert!(parsed.contains_key("ior"));
    assert!(parsed.contains_key("clearcoat"));
    assert!(parsed.contains_key("emissive_strength"));
    // Unset extension keys must be absent.
    assert!(!parsed.contains_key("transmission"));
    assert!(!parsed.contains_key("sheen_color"));
    assert!(!parsed.contains_key("double_sided"));

    // The sampler is an inline table with the loader's field spellings.
    let sampler = parsed
        .get("base_color_sampler")
        .and_then(|v| v.as_table())
        .expect("base_color_sampler inline table");
    assert_eq!(sampler.get("wrap_u").and_then(|v| v.as_str()), Some("clamp"));
    assert_eq!(sampler.get("wrap_v").and_then(|v| v.as_str()), Some("mirror"));
    assert_eq!(sampler.get("mag").and_then(|v| v.as_str()), Some("nearest"));
    assert_eq!(sampler.get("min").and_then(|v| v.as_str()), Some("linear"));

    let clearcoat_sampler = parsed
        .get("clearcoat_sampler")
        .and_then(|v| v.as_table())
        .expect("clearcoat_sampler inline table");
    assert_eq!(clearcoat_sampler.get("wrap_u").and_then(|v| v.as_str()), Some("mirror"));
    assert_eq!(clearcoat_sampler.get("min").and_then(|v| v.as_str()), Some("nearest"));
}

#[test]
fn color_array_preserves_rgba_components_in_order() {
    let encoded = color_array(acacia_core::Color::new(0.25, 0.5, 0.75, 1.0));
    let components: Vec<f64> = encoded.iter().filter_map(|item| item.as_float()).collect();
    assert_eq!(components, vec![0.25, 0.5, 0.75, 1.0]);
}
