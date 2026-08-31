use super::*;

#[test]
fn ufbx_uvs_are_normalized_to_acacia_texture_row_order() {
    let source = include_str!("../../../../tests/fixtures/textured.fbx").replace(
        "a: 0,0, 1,0, 1,1, 0,1, 0,0, 1,0, 1,1, 0,1",
        "a: 0.125,0.25, 1,0, 1,1, 0,1, 0,0, 1,0, 1,1, 0,1",
    );
    let scene = ufbx::load_memory(
        source.as_bytes(),
        ufbx::LoadOpts {
            generate_missing_normals: true,
            ..Default::default()
        },
    )
    .expect("load asymmetric UV fixture");
    let ctx = execute_request("asymmetric-uv.fbx");
    let settings = ResolvedModelImportSettings::resolve(&ModelImportSettings::default(), &ctx)
        .expect("resolve settings");
    let mut external = ExternalTextures::new();
    let texture_id = scene
        .textures
        .iter()
        .next()
        .expect("fixture texture")
        .element
        .element_id;
    external.insert(
        texture_id,
        ExternalTexture {
            bytes: vec![1],
            suggested_name: Some("wood.png".to_string()),
        },
    );

    let document = build_document(&scene, &settings, "fbx-test", &external).unwrap();
    let imported_uv = document.meshes[0].uv_sets[0][0];

    assert_eq!(imported_uv, [0.125, 0.75]);
}
