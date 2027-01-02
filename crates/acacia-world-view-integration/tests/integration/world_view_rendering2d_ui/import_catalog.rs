use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_editor_test_support::world_view::node_2d;
use acacia_editor_test_support::world_view::test_world;
use acacia_loader::AssetServer;
use acacia_render2d::sprite_asset::StoredTextureAtlas;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::import_catalog::publish;
use acacia_rendering_editor::viewport::test_support::import_catalog::sprite_bytes;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use uuid::Uuid;

#[test]
fn viewport_import_catalog_loads_refreshes_and_removes_sprites_and_ui_without_a_player_build() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let (texture_id, atlas_id, sprite_id, document_id) =
        (AssetId::new(), AssetId::new(), AssetId::new(), AssetId::new());
    let mut image = b"ATEX".to_vec();
    for value in [
        acacia_image::ATEX_VERSION,
        1,
        1,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        4,
    ] {
        image.extend_from_slice(&value.to_le_bytes());
    }
    image.extend_from_slice(&[255, 0, 0, 255]);
    publish::<acacia_image::Texture>(project.path(), texture_id, &image);
    let atlas = StoredTextureAtlas {
        texture: texture_id,
        width: 1,
        height: 1,
        key: "fixture".into(),
        sprites: vec![],
        filter_mode: Default::default(),
        alpha_mode: Default::default(),
    };
    publish::<acacia_render2d::TextureAtlas>(
        project.path(),
        atlas_id,
        &acacia_binary::binary_value::encode(&acacia_binary::to_value(atlas).unwrap()).unwrap(),
    );
    publish::<acacia_render2d::Sprite>(project.path(), sprite_id, &sprite_bytes(atlas_id, 1.0));
    let original = acacia_editor_test_support::ui_documents::compiled_bytes(
        "<!DOCTYPE html><html><body><div>first</div></body></html>",
    );
    publish::<acacia_node::NodeAsset>(project.path(), document_id, &original);

    let mut sprite = node_2d(Uuid::new_v4(), [0.0; 2]);
    sprite.components.insert(
        "SpriteRenderer".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Sprite".into(),
            acacia_binary::Value::String(sprite_id.to_string()),
        )])),
    );
    let mut canvas = node_2d(Uuid::new_v4(), [0.0; 2]);
    let canvas_id = canvas.id;
    canvas.components.insert(
        "UICanvas".into(),
        toml::from_str(&format!(
            r#"
Document = "{document_id}"
RenderMode = "ScreenSpaceOverlay"
ScaleMode = "ConstantPixelSize"
TargetWindow = 0
SortOrder = 0
ReferenceResolution = [64.0, 64.0]
ScreenMatchMode = "MatchWidthOrHeight"
MatchWidthOrHeight = 0.5
PixelsPerUnit = 100.0
WorldSize = [1.0, 1.0]
DepthTest = false
FaceCamera = false
"#
        ))
        .unwrap(),
    );
    let mut renderer = ViewportRenderer::new(64, 64);
    assert!(renderer.gpu_ready());
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    renderer
        .apply_authored_renderer(&acacia_loader::RendererManifest::default())
        .unwrap();
    renderer.set_world(&test_world(vec![sprite, canvas])).unwrap();
    let capture = |renderer: &mut ViewportRenderer| {
        let pixels = renderer
            .capture_frame(
                acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap();
        assert_eq!(pixels.len(), 64 * 64 * 4);
        assert_eq!(renderer.debug_stats().sprite_loaded, 1);
    };
    capture(&mut renderer);
    let entity = renderer.app.world.lookup_by_id(canvas_id).unwrap();
    let document = renderer
        .app
        .world
        .get_component::<acacia_ui_mount::UICanvas>(entity)
        .unwrap()
        .document_id_handle()
        .clone();
    assert_eq!(document.state(), AssetState::Loaded);
    assert!(acacia_loader::engine::handle_error(&document).is_none());
    assert!(
        renderer
            .app
            .world
            .resource::<acacia_ui_mount::UIDocumentStore>()
            .get(entity)
            .is_some()
    );
    assert!(
        renderer
            .app
            .world
            .resource::<acacia_ui_mount::UIDocumentAssets>()
            .get(document_id)
            .is_none()
    );

    let revised = acacia_editor_test_support::ui_documents::compiled_bytes(
        "<!DOCTYPE html><html><body><div>second</div></body></html>",
    );
    publish::<acacia_node::NodeAsset>(project.path(), document_id, &revised);
    publish::<acacia_render2d::Sprite>(project.path(), sprite_id, &sprite_bytes(atlas_id, 2.0));
    renderer
        .refresh_imported_assets(&[sprite_id, document_id], &[])
        .unwrap();
    capture(&mut renderer);
    assert_eq!(
        acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&document.get().unwrap()))
            .unwrap(),
        revised
    );
    assert_eq!(
        renderer
            .app
            .world
            .resource::<AssetServer>()
            .get_handle::<acacia_render2d::Sprite>(sprite_id)
            .unwrap()
            .get()
            .unwrap()
            .pixels_per_unit(),
        2.0
    );

    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    for id in [sprite_id, document_id] {
        write.remove_source_records(&acacia_asset::AssetKey::project(format!("assets/{id}.source")).unwrap());
    }
    write.commit().unwrap();
    renderer
        .refresh_imported_assets(&[], &[sprite_id, document_id])
        .unwrap();
    assert!(
        renderer
            .capture_frame(
                acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT
            )
            .is_err()
    );
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system(&mut renderer.app.world);
    assert_eq!(document.state(), AssetState::Missing);
    assert!(
        renderer
            .app
            .world
            .resource::<acacia_ui_mount::UIDocumentStore>()
            .get(entity)
            .is_none()
    );

    publish::<acacia_node::NodeAsset>(project.path(), document_id, &original);
    publish::<acacia_render2d::Sprite>(project.path(), sprite_id, &sprite_bytes(atlas_id, 1.0));
    renderer
        .refresh_imported_assets(&[sprite_id, document_id], &[])
        .unwrap();
    capture(&mut renderer);
    assert_eq!(
        acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&document.get().unwrap()))
            .unwrap(),
        original
    );
}
