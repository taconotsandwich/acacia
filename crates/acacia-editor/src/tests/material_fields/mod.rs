use super::*;

fn keys(material_type: &str) -> Vec<&'static str> {
    material_fields(material_type)
        .unwrap()
        .into_iter()
        .map(|field| field.key)
        .collect()
}

#[test]
fn unlit_descriptor_mirrors_loader() {
    // Every user-meaningful key on `MaterialDef` (loader.rs).
    assert_eq!(
        keys(MATERIAL_TYPE_UNLIT),
        vec![
            "base_color",
            "alpha_mode",
            "albedo_texture",
            "tiling",
            "offset"
        ],
    );
}

#[test]
fn pbr_descriptor_mirrors_loader() {
    // Every user-meaningful key on `PbrMaterialDef` (loader.rs).
    assert_eq!(
        keys(MATERIAL_TYPE_PBR),
        vec![
            "base_color",
            "metallic",
            "roughness",
            "alpha_mode",
            "albedo_texture",
            "normal_texture",
            "metallic_roughness_texture",
            "occlusion_texture",
            "emissive_texture",
            "alpha_texture",
            "emissive_color",
            "normal_scale",
            "occlusion_strength",
            "emissive_strength",
            "tiling",
            "offset",
        ],
    );
}

#[test]
fn stylized_descriptor_mirrors_loader() {
    // Every user-meaningful key on `StylizedMaterialDef` (loader.rs).
    assert_eq!(
        keys(MATERIAL_TYPE_STYLIZED),
        vec![
            "base_color",
            "shade_color",
            "rim_color",
            "outline_color",
            "alpha_mode",
            "albedo_texture",
            "normal_texture",
            "shade_texture",
            "shade_mask_texture",
            "matcap_texture",
            "matcap_mask_texture",
            "rim_mask_texture",
            "outline_mask_texture",
            "tiling",
            "offset",
            "shadow_strength",
            "shadow_threshold",
            "shadow_softness",
            "matcap_strength",
            "rim_strength",
            "rim_width",
            "outline_width",
            "double_sided",
        ],
    );
}

#[test]
fn unknown_material_type_has_no_fields() {
    assert!(material_fields("acacia.material.bogus").is_none());
    assert!(material_fields("").is_none());
    assert!(!is_material_type("acacia.material.bogus"));
    assert!(is_material_type(MATERIAL_TYPE_PBR));
}

#[test]
fn color_and_vec_fields_use_expected_types() {
    let fields = material_fields(MATERIAL_TYPE_PBR).unwrap();
    let by_key = |key: &str| fields.iter().find(|field| field.key == key).unwrap();
    assert_eq!(by_key("base_color").ty, FieldType::Color);
    assert_eq!(by_key("metallic").ty, FieldType::F32);
    assert_eq!(by_key("tiling").ty, FieldType::Vec2);
    assert_eq!(by_key("alpha_mode").ty, FieldType::String);
    match &by_key("albedo_texture").ty {
        FieldType::AssetRef {
            asset_type: Some(asset_type),
        } => assert_eq!(asset_type.key.as_str(), "acacia.image.texture"),
        other => panic!("expected typed Texture AssetRef, got {other:?}"),
    }
    for key in [
        "normal_texture",
        "metallic_roughness_texture",
        "occlusion_texture",
        "emissive_texture",
        "alpha_texture",
    ] {
        match &by_key(key).ty {
            FieldType::AssetRef {
                asset_type: Some(asset_type),
            } => assert_eq!(asset_type.key.as_str(), "acacia.image.texture"),
            other => panic!("expected typed Texture AssetRef for {key}, got {other:?}"),
        }
    }
}
