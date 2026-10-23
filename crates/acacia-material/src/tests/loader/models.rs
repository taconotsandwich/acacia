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
    assert!(PbrMaterialLoader
        .load(&bake(br#"shading_model = "fur""#), &mut ctx)
        .is_err());
}
