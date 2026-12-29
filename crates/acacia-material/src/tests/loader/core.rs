use acacia_core::Color;

use super::*;

#[test]
fn load_basic_material() {
    let toml = br#"base_color = [1.0, 0.0, 0.0, 1.0]"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = MaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.base_color, Color::new(1.0, 0.0, 0.0, 1.0));
    assert!(mat.albedo_texture.is_none());
    assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
    assert!(ctx.dependencies.is_empty());
}

#[test]
fn load_material_with_texture_dep() {
    let toml = br#"
base_color = [1.0, 1.0, 1.0, 1.0]
albedo_texture = "550e8400-e29b-41d4-a716-446655440000"
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = MaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(ctx.dependencies.len(), 1);
    let expected_id: AssetId = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    assert_eq!(ctx.dependencies[0], expected_id);
    assert_eq!(mat.albedo_texture.as_ref().map(Handle::id), Some(expected_id));
}

#[test]
fn load_material_alpha_modes() {
    let opaque_toml = br#"alpha_mode = "opaque""#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = MaterialLoader.load(&bake(opaque_toml), &mut ctx).unwrap();
    assert_eq!(mat.alpha_mode, AlphaMode::Opaque);

    let blend_toml = br#"alpha_mode = "blend""#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = MaterialLoader.load(&bake(blend_toml), &mut ctx).unwrap();
    assert_eq!(mat.alpha_mode, AlphaMode::Blend);

    let cutoff_toml = br#"alpha_mode = "cutoff:0.5""#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = MaterialLoader.load(&bake(cutoff_toml), &mut ctx).unwrap();
    assert_eq!(mat.alpha_mode, AlphaMode::Cutoff(0.5));
}

#[test]
fn load_material_defaults() {
    let toml = b"";
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = MaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.base_color, Color::WHITE);
    assert!(mat.albedo_texture.is_none());
    assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
}

#[test]
fn load_material_with_tiling_offset() {
    let toml = br#"
base_color = [1.0, 1.0, 1.0, 1.0]
tiling = [2.0, 3.0]
offset = [0.5, 0.25]
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = MaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.tiling, [2.0, 3.0]);
    assert_eq!(mat.offset, [0.5, 0.25]);
}

#[test]
fn load_pbr_material_with_texture_deps() {
    let toml = br#"
base_color = [0.8, 0.7, 0.6, 1.0]
metallic = 0.25
roughness = 0.4
albedo_texture = "550e8400-e29b-41d4-a716-446655440000"
normal_texture = "550e8400-e29b-41d4-a716-446655440001"
emissive_texture = "550e8400-e29b-41d4-a716-446655440002"
emissive_color = [0.1, 0.2, 0.3]
emissive_strength = 2.0
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.base_color, Color::new(0.8, 0.7, 0.6, 1.0));
    assert_eq!(mat.metallic, 0.25);
    assert_eq!(mat.roughness, 0.4);
    assert_eq!(mat.emissive_color, [0.1, 0.2, 0.3]);
    assert_eq!(mat.emissive_strength, 2.0);
    assert_eq!(ctx.dependencies.len(), 3);
    assert!(mat.albedo_texture.is_some());
    assert!(mat.normal_texture.is_some());
    assert!(mat.emissive_texture.is_some());
}

#[test]
fn double_sided_defaults_false_and_round_trips() {
    // V1 defines an omitted `double_sided` field as false.
    let mut ctx = LoadContext::new(AssetId::new());
    let unlit_default = MaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert!(!unlit_default.double_sided);

    let mut ctx = LoadContext::new(AssetId::new());
    let unlit_on = MaterialLoader.load(&bake(b"double_sided = true"), &mut ctx).unwrap();
    assert!(unlit_on.double_sided);

    let mut ctx = LoadContext::new(AssetId::new());
    let pbr_default = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert!(!pbr_default.double_sided);

    let mut ctx = LoadContext::new(AssetId::new());
    let pbr_on = PbrMaterialLoader.load(&bake(b"double_sided = true"), &mut ctx).unwrap();
    assert!(pbr_on.double_sided);
}

#[test]
fn uv_rotation_defaults_zero_and_round_trips() {
    // V1 defines an omitted `uv_rotation` field as 0.0 (identity).
    let mut ctx = LoadContext::new(AssetId::new());
    let unlit_default = MaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(unlit_default.uv_rotation, 0.0);

    let mut ctx = LoadContext::new(AssetId::new());
    let unlit_rot = MaterialLoader
        .load(&bake(b"uv_rotation = 1.5707964"), &mut ctx)
        .unwrap();
    assert_eq!(unlit_rot.uv_rotation, std::f32::consts::FRAC_PI_2);

    let mut ctx = LoadContext::new(AssetId::new());
    let pbr_default = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(pbr_default.uv_rotation, 0.0);

    let mut ctx = LoadContext::new(AssetId::new());
    let pbr_rot = PbrMaterialLoader
        .load(&bake(b"uv_rotation = 1.5707964"), &mut ctx)
        .unwrap();
    assert_eq!(pbr_rot.uv_rotation, std::f32::consts::FRAC_PI_2);
}

#[test]
fn load_stylized_material_with_texture_deps() {
    let toml = br#"
base_color = [0.9, 0.8, 0.7, 1.0]
shade_color = [0.5, 0.4, 0.7, 1.0]
rim_color = [0.8, 0.7, 1.0, 0.5]
outline_color = [0.02, 0.02, 0.03, 1.0]
albedo_texture = "550e8400-e29b-41d4-a716-446655440000"
normal_texture = "550e8400-e29b-41d4-a716-446655440001"
shade_texture = "550e8400-e29b-41d4-a716-446655440002"
shade_mask_texture = "550e8400-e29b-41d4-a716-446655440003"
matcap_texture = "550e8400-e29b-41d4-a716-446655440004"
matcap_mask_texture = "550e8400-e29b-41d4-a716-446655440005"
rim_mask_texture = "550e8400-e29b-41d4-a716-446655440006"
outline_mask_texture = "550e8400-e29b-41d4-a716-446655440007"
shadow_strength = 0.7
shadow_threshold = 0.45
shadow_softness = 0.12
matcap_strength = 0.35
rim_strength = 0.2
rim_width = 2.5
outline_width = 0.1
double_sided = false
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = StylizedMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(mat.base_color, Color::new(0.9, 0.8, 0.7, 1.0));
    assert_eq!(mat.shade_color, Color::new(0.5, 0.4, 0.7, 1.0));
    assert_eq!(mat.rim_color, Color::new(0.8, 0.7, 1.0, 0.5));
    assert_eq!(mat.outline_color, Color::new(0.02, 0.02, 0.03, 1.0));
    assert_eq!(mat.shadow_strength, 0.7);
    assert_eq!(mat.shadow_threshold, 0.45);
    assert_eq!(mat.shadow_softness, 0.12);
    assert_eq!(mat.matcap_strength, 0.35);
    assert_eq!(mat.rim_strength, 0.2);
    assert_eq!(mat.rim_width, 2.5);
    assert_eq!(mat.outline_width, 0.1);
    assert!(!mat.double_sided);
    assert_eq!(ctx.dependencies.len(), 8);
    assert!(mat.albedo_texture.is_some());
    assert!(mat.normal_texture_asset.is_some());
    assert!(mat.shade_texture_asset.is_some());
    assert!(mat.shade_mask_texture_asset.is_some());
    assert!(mat.matcap_texture_asset.is_some());
    assert!(mat.matcap_mask_texture_asset.is_some());
    assert!(mat.rim_mask_texture_asset.is_some());
    assert!(mat.outline_mask_texture_asset.is_some());
}

#[test]
fn a_stylized_file_without_colors_holds_those_of_a_new_material() {
    let mut ctx = LoadContext::new(AssetId::new());
    let mat = StylizedMaterialLoader
        .load(&bake(b"rim_width = 2.5"), &mut ctx)
        .unwrap();
    let new = StylizedMaterial::default();
    assert_eq!(
        [mat.base_color, mat.shade_color, mat.rim_color, mat.outline_color],
        [new.base_color, new.shade_color, new.rim_color, new.outline_color]
    );
}

#[test]
fn load_invalid_binary_fails() {
    let bytes = b"this is not a binary material";
    let mut ctx = LoadContext::new(AssetId::new());
    let result = MaterialLoader.load(bytes, &mut ctx);
    assert!(result.is_err());
    match result.unwrap_err() {
        AssetError::Deserialize(_) => {}
        other => panic!("expected Deserialize error, got: {other:?}"),
    }
}
