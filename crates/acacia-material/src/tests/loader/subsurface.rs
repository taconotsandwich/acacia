use super::*;

const PROFILE: &str = "550e8400-e29b-41d4-a716-446655440060";

#[test]
fn subsurface_keeps_its_profile_asset_dependency() {
    let source = format!("diffusion_profile = \"{PROFILE}\"\nsubsurface_mask = 0.75");
    let mut ctx = LoadContext::new(AssetId::new());
    let material = PbrMaterialLoader
        .load(&bake(source.as_bytes()), &mut ctx)
        .unwrap();
    assert_eq!(ctx.dependencies, vec![PROFILE.parse::<AssetId>().unwrap()]);
    assert!(
        material
            .pass_info()
            .passes
            .contains(MaterialPassMask::GBUFFER)
    );
}

#[test]
fn subsurface_rejects_transmission_and_extension_combinations() {
    for extension in [
        "transmission = 0.5",
        "clearcoat = 0.5",
        "sheen_color = [0.25, 0.0, 0.0]",
        "anisotropy_strength = 0.5",
        "specular = 0.5",
    ] {
        let source = format!("diffusion_profile = \"{PROFILE}\"\n{extension}");
        let mut ctx = LoadContext::new(AssetId::new());
        let result = PbrMaterialLoader.load(&bake(source.as_bytes()), &mut ctx);
        let error = result.expect_err("subsurface must reject an active extension or refraction");
        assert!(error.to_string().contains("subsurface"), "{error}");
    }
}

#[test]
fn packed_volume_masks_and_eye_iris_maps_do_not_engage_refraction_or_coat() {
    for model in ["standard", "eye"] {
        let source = format!(
            r#"
diffusion_profile = "{PROFILE}"
shading_model = "{model}"
transmission_texture = "550e8400-e29b-41d4-a716-446655440061"
subsurface_mask = 0.5
subsurface_thickness = 0.25
"#
        );
        let mut ctx = LoadContext::new(AssetId::new());
        let material = PbrMaterialLoader
            .load(&bake(source.as_bytes()), &mut ctx)
            .unwrap();
        assert!(!material.has_transmission());
        assert!(
            material
                .pass_info()
                .passes
                .contains(MaterialPassMask::GBUFFER)
        );
        assert_eq!(material.subsurface_mask, 0.5);
        assert_eq!(material.subsurface_thickness, 0.25);
        assert_eq!(ctx.dependencies.len(), 2);
    }
    let source = format!(
        r#"
diffusion_profile = "{PROFILE}"
shading_model = "eye"
clearcoat_texture = "550e8400-e29b-41d4-a716-446655440062"
clearcoat_normal_texture = "550e8400-e29b-41d4-a716-446655440063"
"#
    );
    let mut ctx = LoadContext::new(AssetId::new());
    let material = PbrMaterialLoader
        .load(&bake(source.as_bytes()), &mut ctx)
        .unwrap();
    assert_eq!(material.shading_model, crate::ShadingModel::Eye);
    assert!(material.clearcoat_texture.is_some() && material.clearcoat_normal_texture.is_some());
    assert_eq!(ctx.dependencies.len(), 3);
}

#[test]
fn subsurface_controls_reject_invalid_ranges_and_keep_exact_endpoints() {
    for field in ["subsurface_mask", "subsurface_thickness"] {
        for value in [-0.1, 1.1] {
            let source = format!("{field} = {value}");
            let mut ctx = LoadContext::new(AssetId::new());
            assert!(
                PbrMaterialLoader
                    .load(&bake(source.as_bytes()), &mut ctx)
                    .is_err()
            );
        }
        for value in [0.0, 1.0] {
            let source = format!("{field} = {value}");
            let mut ctx = LoadContext::new(AssetId::new());
            PbrMaterialLoader
                .load(&bake(source.as_bytes()), &mut ctx)
                .unwrap();
        }
    }
}
