use super::*;
use crate::ShadingModel;

#[test]
fn a_hair_material_loads_its_model_and_strands() {
    let mut ctx = LoadContext::new(AssetId::new());
    let standard = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!(standard.shading_model, ShadingModel::Standard);
    assert_eq!(standard.hair().specular, 0.5);

    let toml = br#"
shading_model = "hair"
hair_specular = 0.25
hair_shift = -0.05
hair_scatter = 2.0
specular = 0.5
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let hair = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(hair.shading_model, ShadingModel::Hair);
    assert_eq!(hair.hair_specular, 0.25);
    assert_eq!(hair.hair_shift, -0.05);
    assert_eq!(hair.hair_scatter, 1.0);
    // Hair has no extension lobes, so a specular tint keeps it deferred.
    assert!(hair.pass_info().passes.contains(MaterialPassMask::GBUFFER));

    let mut ctx = LoadContext::new(AssetId::new());
    assert!(
        PbrMaterialLoader
            .load(&bake(br#"shading_model = "fur""#), &mut ctx)
            .is_err()
    );
}

#[test]
fn an_eye_material_loads_its_model_and_cornea() {
    let mut ctx = LoadContext::new(AssetId::new());
    let standard = PbrMaterialLoader.load(&bake(b""), &mut ctx).unwrap();
    assert_eq!([standard.cornea_ior, standard.iris_depth], [1.376, 0.0]);

    let toml = br#"
shading_model = "eye"
cornea_ior = 1.4
iris_depth = 0.3
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let eye = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!(eye.shading_model, ShadingModel::Eye);
    assert_eq!([eye.cornea_ior, eye.iris_depth], [1.4, 0.3]);
    assert!(eye.pass_info().passes.contains(MaterialPassMask::GBUFFER));

    // A cornea no denser than air and an iris above the surface clamp.
    let toml = br#"
shading_model = "eye"
cornea_ior = 0.5
iris_depth = -1.0
"#;
    let mut ctx = LoadContext::new(AssetId::new());
    let eye = PbrMaterialLoader.load(&bake(toml), &mut ctx).unwrap();
    assert_eq!([eye.cornea_ior, eye.iris_depth], [1.0, 0.0]);
}
