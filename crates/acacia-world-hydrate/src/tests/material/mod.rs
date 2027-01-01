use super::*;
use crate::test_artifacts::Artifacts;
use acacia_ecs::Component;
use acacia_image::ImageFormat;
use acacia_material::PbrMaterial;

fn material_artifact(source: &str) -> Vec<u8> {
    let value = toml::from_str::<acacia_binary::Value>(source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

fn world_with_material_renderer(material_id: AssetId) -> World {
    let renderer = MeshRenderer::default().with_material(MaterialId(material_id).into());
    world_with("MeshRenderer", renderer, true)
}

/// A world with a `MaterialStore` and one entity that carries `renderer`.
fn world_with<R: Component>(name: &'static str, renderer: R, active: bool) -> World {
    let mut world = World::new();
    world.register_component::<R>(name);
    world.insert_resource(MaterialStore::new());
    let entity = world.spawn();
    world.add_component(entity, renderer);
    world.set_active(entity, active);
    world
}

fn billboard(material_id: AssetId) -> BillboardRenderer {
    BillboardRenderer::default().with_material(MaterialId(material_id).into())
}

fn decal(material_id: AssetId) -> Decal {
    Decal::default().with_material(MaterialId(material_id).into())
}

/// `renderer` alone hydrates the PBR material it names, active and inactive.
fn assert_hydrates_its_material<R: Component>(name: &'static str, renderer: fn(AssetId) -> R) {
    for active in [true, false] {
        let material_id = AssetId::new();
        let texture_id = AssetId::new();
        let material_bytes = pbr_material_with_albedo(texture_id);
        let texture_bytes = atex_1x1([10, 20, 30, 255]);
        let mut world = world_with(name, renderer(material_id), active);
        let loaded = hydrate_material_assets(
            &mut world,
            &Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone())),
            &Artifacts::new(|id| (id == texture_id).then(|| texture_bytes.clone())),
        );
        assert_eq!(loaded, 1, "{name}, active: {active}");
        assert!(base_texture_loaded(&world, material_id), "{name}, active: {active}");
    }
}

fn pbr_material_with_albedo(texture_id: AssetId) -> Vec<u8> {
    material_artifact(&format!(
        "type = \"acacia.material.pbrmaterial\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         albedo_texture = \"{texture_id}\"\n"
    ))
}

fn pbr_material_with_anisotropy(texture_id: AssetId) -> Vec<u8> {
    material_artifact(&format!(
        "type = \"acacia.material.pbrmaterial\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         anisotropy_texture = \"{texture_id}\"\n"
    ))
}

fn stylized_material_with_effect_masks(rim_mask_id: AssetId, outline_mask_id: AssetId) -> Vec<u8> {
    material_artifact(&format!(
        "type = \"acacia.material.stylizedmaterial\"\n\n\
         base_color = [1.0, 1.0, 1.0, 1.0]\n\
         rim_mask_texture = \"{rim_mask_id}\"\n\
         outline_mask_texture = \"{outline_mask_id}\"\n"
    ))
}

fn atex_1x1(pixel: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ATEX");
    bytes.extend_from_slice(&acacia_image::ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&ImageFormat::Rgba8.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&4u32.to_le_bytes());
    bytes.extend_from_slice(&pixel);
    bytes
}

fn png_1x1(pixel: [u8; 4]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let img = image::RgbaImage::from_pixel(1, 1, image::Rgba(pixel));
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut buf, image::ImageFormat::Png)
        .unwrap();
    buf.into_inner()
}

fn base_texture_loaded(world: &World, material_id: AssetId) -> bool {
    let store = world.get_resource::<MaterialStore>().unwrap();
    let material = store.material(MaterialId(material_id)).unwrap();
    let MaterialTextureSources::Pbr(textures) = material.texture_sources() else {
        return false;
    };
    textures.base.asset.is_some_and(|handle| handle.get().is_some())
}

#[test]
fn hydrates_albedo_texture_from_baked_cache() {
    let material_id = AssetId::new();
    let texture_id = AssetId::new();
    let material_bytes = pbr_material_with_albedo(texture_id);
    let texture_bytes = atex_1x1([10, 20, 30, 255]);
    let mut world = world_with_material_renderer(material_id);

    let loaded = hydrate_material_assets(
        &mut world,
        &Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone())),
        &Artifacts::new(|id| (id == texture_id).then(|| texture_bytes.clone())),
    );

    assert_eq!(loaded, 1, "the material should hydrate");
    assert!(
        base_texture_loaded(&world, material_id),
        "the albedo handle should carry the decoded ATEX image"
    );
    let store = world.get_resource::<MaterialStore>().unwrap();
    let material = store.material(MaterialId(material_id)).unwrap();
    let MaterialTextureSources::Pbr(textures) = material.texture_sources() else {
        panic!("expected a PBR material");
    };
    let image = textures.base.asset.unwrap().get().unwrap();
    assert_eq!((image.width(), image.height()), (1, 1));
    assert_eq!(acacia_image::engine::texture_data(&image), vec![10, 20, 30, 255]);
}

#[test]
fn a_billboard_hydrates_its_material() {
    assert_hydrates_its_material("BillboardRenderer", billboard);
}

#[test]
fn an_instanced_mesh_renderer_hydrates_its_material() {
    assert_hydrates_its_material("InstancedMeshRenderer", |material_id| {
        InstancedMeshRenderer::default()
            .with_material(MaterialId(material_id).into())
            .unwrap()
    });
}

#[test]
fn a_decal_hydrates_its_material() {
    assert_hydrates_its_material("Decal", decal);
}

#[test]
fn a_decal_hydrates_no_project_material_and_reports_none() {
    let material_id = AssetId::new();
    let material_bytes = material_artifact("type = \"acacia.material.materialinstance\"\n");
    let mut world = world_with("Decal", decal(material_id), true);
    let materials = Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone()));
    let textures = Artifacts::new(|_| panic!("a decal draws no project material"));
    assert_eq!(hydrate_material_assets(&mut world, &materials, &textures), 0);
    assert!(materials.undecodable().is_empty());
    let store = world.get_resource::<MaterialStore>().unwrap();
    assert!(!store.contains(MaterialId(material_id)));
}

#[test]
fn a_decal_that_names_no_asset_reports_nothing() {
    let mut world = world_with("Decal", Decal::default(), true);
    let materials = Artifacts::new(|_| None);
    let textures = Artifacts::new(|_| panic!("a decal without a material reads no texture"));
    assert_eq!(hydrate_material_assets(&mut world, &materials, &textures), 0);
    assert!(materials.undecodable().is_empty());
}

#[test]
fn raw_png_texture_artifact_is_rejected() {
    let material_id = AssetId::new();
    let texture_id = AssetId::new();
    let material_bytes = pbr_material_with_albedo(texture_id);
    let png_bytes = png_1x1([200, 100, 50, 255]);
    let mut world = world_with_material_renderer(material_id);

    let textures = Artifacts::new(|id| (id == texture_id).then(|| png_bytes.clone()));
    let loaded = hydrate_material_assets(
        &mut world,
        &Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone())),
        &textures,
    );

    assert_eq!(loaded, 1, "the material itself should hydrate");
    assert_eq!(
        textures.undecodable(),
        [texture_id],
        "the texture reader hears it does not decode"
    );
    assert!(
        !base_texture_loaded(&world, material_id),
        "raw PNG artifacts are not a supported import output; the handle \
         must stay unloaded so the white fallback renders"
    );
}

#[test]
fn hydrates_an_extension_texture_handle() {
    let material_id = AssetId::new();
    let texture_id = AssetId::new();
    let material_bytes = pbr_material_with_anisotropy(texture_id);
    let tex_bytes = atex_1x1([10, 20, 30, 255]);
    let mut world = world_with_material_renderer(material_id);

    let loaded = hydrate_material_assets(
        &mut world,
        &Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone())),
        &Artifacts::new(|id| (id == texture_id).then(|| tex_bytes.clone())),
    );

    assert_eq!(loaded, 1);
    let store = world.get_resource::<MaterialStore>().unwrap();
    let material = store.material(MaterialId(material_id)).unwrap();
    let MaterialTextureSources::Pbr(textures) = material.texture_sources() else {
        panic!("expected a PBR material");
    };
    let image = textures
        .anisotropy
        .asset
        .unwrap()
        .get()
        .expect("the extension texture handle should be hydrated");
    assert_eq!(acacia_image::engine::texture_data(&image), vec![10, 20, 30, 255]);
}

#[test]
fn hydrates_stylized_effect_mask_handles() {
    let material_id = AssetId::new();
    let rim_mask_id = AssetId::new();
    let outline_mask_id = AssetId::new();
    let material_bytes = stylized_material_with_effect_masks(rim_mask_id, outline_mask_id);
    let rim_mask_bytes = atex_1x1([64, 0, 0, 255]);
    let outline_mask_bytes = atex_1x1([192, 0, 0, 255]);
    let mut world = world_with_material_renderer(material_id);

    let loaded = hydrate_material_assets(
        &mut world,
        &Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone())),
        &Artifacts::new(|id| match id {
            id if id == rim_mask_id => Some(rim_mask_bytes.clone()),
            id if id == outline_mask_id => Some(outline_mask_bytes.clone()),
            _ => None,
        }),
    );

    assert_eq!(loaded, 1);
    let store = world.get_resource::<MaterialStore>().unwrap();
    let material = store.material(MaterialId(material_id)).unwrap();
    let MaterialTextureSources::Stylized(textures) = material.texture_sources() else {
        panic!("expected a stylized material");
    };
    let rim_mask = textures.rim_mask.asset.unwrap().get().unwrap();
    let outline_mask = textures.outline_mask.asset.unwrap().get().unwrap();
    assert_eq!(acacia_image::engine::texture_data(&rim_mask), vec![64, 0, 0, 255]);
    assert_eq!(acacia_image::engine::texture_data(&outline_mask), vec![192, 0, 0, 255]);
}

#[test]
fn direct_hydration_cleanup_preserves_programmatic_materials() {
    let imported_id = AssetId::new();
    let retained_id = AssetId::new();
    let texture_id = AssetId::new();
    let material_bytes = pbr_material_with_albedo(texture_id);
    let texture_bytes = atex_1x1([10, 20, 30, 255]);
    let mut world = world_with_material_renderer(imported_id);
    world
        .get_resource_mut::<MaterialStore>()
        .unwrap()
        .insert(MaterialId(retained_id), PbrMaterial::default());

    assert_eq!(
        hydrate_material_assets(
            &mut world,
            &Artifacts::new(|id| (id == imported_id).then(|| material_bytes.clone())),
            &Artifacts::new(|id| (id == texture_id).then(|| texture_bytes.clone())),
        ),
        1
    );
    assert_eq!(clear_direct_hydrated_material_assets(&mut world), 1);

    let store = world.get_resource::<MaterialStore>().unwrap();
    assert!(!store.contains(MaterialId(imported_id)));
    assert!(store.contains(MaterialId(retained_id)));
    drop(store);
    assert_eq!(clear_direct_hydrated_material_assets(&mut world), 0);
}

#[test]
fn texture_hydration_is_idempotent() {
    let material_id = AssetId::new();
    let texture_id = AssetId::new();
    let material_bytes = pbr_material_with_albedo(texture_id);
    let tex_bytes = atex_1x1([1, 2, 3, 255]);
    let mut world = world_with_material_renderer(material_id);

    let first = hydrate_material_assets(
        &mut world,
        &Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone())),
        &Artifacts::new(|id| (id == texture_id).then(|| tex_bytes.clone())),
    );
    assert_eq!(first, 1);
    assert!(base_texture_loaded(&world, material_id));

    let second = hydrate_material_assets(
        &mut world,
        &Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone())),
        &Artifacts::new(|_| panic!("texture resolver must not run once the material is loaded")),
    );
    assert_eq!(second, 0, "an already-loaded material is skipped");
    assert!(
        base_texture_loaded(&world, material_id),
        "the texture stays loaded across passes"
    );
}

#[test]
fn missing_texture_leaves_the_handle_unloaded() {
    let material_id = AssetId::new();
    let texture_id = AssetId::new();
    let material_bytes = pbr_material_with_albedo(texture_id);
    let mut world = world_with_material_renderer(material_id);

    let loaded = hydrate_material_assets(
        &mut world,
        &Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone())),
        &Artifacts::new(|_| None),
    );

    assert_eq!(loaded, 1, "the material still hydrates");
    assert!(
        !base_texture_loaded(&world, material_id),
        "an unresolved texture leaves its handle unloaded"
    );
}

#[test]
fn untextured_material_hydrates_without_textures() {
    let material_id = AssetId::new();
    let material_bytes =
        material_artifact("type = \"acacia.material.unlitmaterial\"\n\nbase_color = [1.0, 1.0, 1.0, 1.0]\n");
    let mut world = world_with_material_renderer(material_id);
    let materials = Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone()));

    let loaded = hydrate_material_assets(
        &mut world,
        &materials,
        &Artifacts::new(|_| panic!("an untextured material must not resolve any texture")),
    );

    assert_eq!(loaded, 1);
    assert!(materials.undecodable().is_empty());
    let store = world.get_resource::<MaterialStore>().unwrap();
    let material = store.material(MaterialId(material_id)).unwrap();
    assert!(matches!(material.texture_sources(), MaterialTextureSources::Unlit(_)));
}

#[test]
fn a_material_that_does_not_decode_is_handed_back_and_left_out() {
    let material_id = AssetId::new();
    let mut world = world_with_material_renderer(material_id);
    let materials = Artifacts::new(|id| (id == material_id).then(|| b"written by an older engine".to_vec()));
    let textures = Artifacts::new(|_| panic!("a material that does not decode reads no texture"));

    let loaded = hydrate_material_assets(&mut world, &materials, &textures);

    assert_eq!(loaded, 0);
    assert_eq!(materials.undecodable(), [material_id]);
    assert!(textures.undecodable().is_empty());
    assert!(
        !world
            .get_resource::<MaterialStore>()
            .unwrap()
            .contains(MaterialId(material_id))
    );
}

#[test]
fn untyped_scaffold_material_hydrates_as_unlit() {
    let material_id = AssetId::new();
    let material_bytes = material_artifact("base_color = [0.25, 0.5, 0.75, 1.0]\nalpha_mode = \"opaque\"\n");
    let mut world = world_with_material_renderer(material_id);
    let materials = Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone()));
    let textures = Artifacts::new(|_| None);

    let loaded = hydrate_material_assets(&mut world, &materials, &textures);

    assert_eq!(loaded, 1);
    assert!(materials.undecodable().is_empty());
    let store = world.get_resource::<MaterialStore>().unwrap();
    let material = store.material(MaterialId(material_id)).unwrap();
    assert!(matches!(material.texture_sources(), MaterialTextureSources::Unlit(_)));
}

#[test]
fn material_instance_is_left_for_authored_material_path() {
    let material_id = AssetId::new();
    let shader_id = AssetId::new();
    let material_bytes = material_artifact(&format!(
        "type = \"acacia.material.materialinstance\"\n\
         version = 1\n\
         shader = \"{shader_id}\"\n"
    ));
    let mut world = world_with_material_renderer(material_id);
    let materials = Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone()));
    let textures = Artifacts::new(|_| panic!("authored material instances hydrate through AssetServer"));

    let loaded = hydrate_material_assets(&mut world, &materials, &textures);

    assert_eq!(loaded, 0);
    assert!(materials.undecodable().is_empty());
    assert!(
        !world
            .get_resource::<MaterialStore>()
            .unwrap()
            .contains(MaterialId(material_id))
    );
}

#[test]
fn unknown_or_non_string_material_type_is_reported_undecodable_and_not_drawn_as_unlit() {
    for source in [
        "type = \"acacia.material.customunknown\"\nbase_color = [1.0, 1.0, 1.0, 1.0]\n",
        "type = 42\nbase_color = [1.0, 1.0, 1.0, 1.0]\n",
    ] {
        let material_id = AssetId::new();
        let material_bytes = material_artifact(source);
        let mut world = world_with_material_renderer(material_id);
        let materials = Artifacts::new(|id| (id == material_id).then(|| material_bytes.clone()));
        let textures = Artifacts::new(|_| panic!("unknown material type reads no texture"));

        let loaded = hydrate_material_assets(&mut world, &materials, &textures);

        assert_eq!(loaded, 0, "source: {source}");
        assert_eq!(materials.undecodable(), [material_id], "source: {source}");
        assert!(
            !world
                .get_resource::<MaterialStore>()
                .unwrap()
                .contains(MaterialId(material_id)),
            "source: {source}"
        );
    }
}
