use super::*;

#[test]
fn asset_references_include_texture_and_material_slots_without_empty_defaults() {
    let mut settings = ModelImportSettings::default();
    settings
        .textures
        .insert("albedo.png".to_owned(), " project://assets/albedo.png ".to_owned());
    settings.textures.insert("unused.png".to_owned(), " ".to_owned());
    settings.materials.insert(
        "Body".to_owned(),
        MaterialSettingsFile {
            base_color: acacia_core::Color::WHITE,
            alpha_mode: "opaque".to_owned(),
            metallic: 0.0,
            roughness: 1.0,
            emissive_color: [0.0; 3],
            emissive_strength: 1.0,
            tiling: [1.0; 2],
            offset: [0.0; 2],
            albedo_texture: Some("project://assets/albedo.png".to_owned()),
            normal_texture: Some(" project://assets/normal.png ".to_owned()),
            shade_texture: None,
            shade_mask_texture: None,
            matcap_texture: None,
            matcap_mask_texture: None,
            rim_mask_texture: None,
            outline_mask_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: Some(String::new()),
            alpha_texture: None,
            shade_color: acacia_core::Color::CLEAR,
            rim_color: acacia_core::Color::CLEAR,
            outline_color: acacia_core::Color::CLEAR,
            shadow_strength: 0.0,
            shadow_threshold: 0.0,
            shadow_softness: 0.0,
            matcap_strength: 0.0,
            rim_strength: 0.0,
            rim_width: 0.0,
            outline_width: 0.0,
            double_sided: false,
        },
    );

    assert_eq!(
        settings.asset_references(),
        [
            "project://assets/albedo.png".to_owned(),
            "project://assets/normal.png".to_owned(),
        ]
    );
}

#[test]
fn capabilities_and_lod_defaults_expose_expected_values() {
    assert_eq!(ModelImportCapabilities::gltf(true, true).format_name(), "glTF");
    assert_eq!(ModelImportCapabilities::fbx(true, true).format_name(), "FBX");
    assert_eq!(ModelImportCapabilities::obj(true).format_name(), "OBJ");
    assert_eq!(default_lod_error(), 0.02);
    assert_eq!(LodSettings::default().target_error, 0.02);
}
