use super::asset_hydration::record_import_output;
use super::*;
use acacia_core::Asset;
use acacia_loader::{AssetServer, HandleState};
use acacia_render2d::sprite_asset::{StoredSprite, StoredTextureAtlas};
use std::path::Path;

pub(super) fn publish<T: Asset>(root: &Path, id: AssetId, bytes: &[u8]) {
    record_import_output(root, id, bytes, T::TYPE_NAME);
}

pub(super) fn sprite_bytes(atlas: AssetId, pixels_per_unit: f32) -> Vec<u8> {
    let stored = StoredSprite {
        atlas,
        rect: acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::ONE),
        trim_rect: None,
        pivot: [0.5, 0.5],
        pixels_per_unit,
        border: None,
        mesh: None,
        physics_shape: None,
        normal_map: None,
        color_space: Default::default(),
        premultiplied: true,
        filter: Default::default(),
        wrap: Default::default(),
    };
    acacia_binary::binary_value::encode(&acacia_binary::to_value(stored).unwrap()).unwrap()
}

#[test]
fn viewport_import_catalog_requires_ui_documents_before_capturing_a_ui_only_world() {
    let project = tempfile::tempdir().unwrap();
    let mut renderer = ViewportRenderer::new(64, 64);
    assert!(renderer.gpu_ready());
    let document_id = AssetId::new();
    let document = renderer
        .app
        .world
        .resource::<AssetServer>()
        .load::<acacia_ui::CompiledUiDocument>(document_id);
    let entity = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(document.clone()));
    let error = renderer
        .capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap_err();
    assert!(error.contains("ui_documents=1"), "{error}");
    assert!(error.contains("failed=1"), "{error}");
    assert_eq!(renderer.completed_readbacks, 0);

    let bytes =
        crate::test_ui_documents::compiled_bytes("<html><body><panel>ready</panel></body></html>");
    publish::<acacia_ui::CompiledUiDocument>(project.path(), document_id, &bytes);
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path())
        .unwrap();
    let pixels = renderer
        .capture_frame(
            acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(pixels.len(), 64 * 64 * 4);
    assert_eq!(document.state(), HandleState::Loaded);
    assert!(
        renderer
            .app
            .world
            .resource::<acacia_ui::UiDocumentStore>()
            .get(entity)
            .is_some()
    );
}

#[test]
fn viewport_import_catalog_loads_refreshes_and_removes_sprites_and_ui_without_a_player_build() {
    let project = tempfile::tempdir().unwrap();
    let (texture_id, atlas_id, sprite_id, document_id) = (
        AssetId::new(),
        AssetId::new(),
        AssetId::new(),
        AssetId::new(),
    );
    let mut image = b"ATEX".to_vec();
    for value in [
        1u32,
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
    let original =
        crate::test_ui_documents::compiled_bytes("<html><body><panel>first</panel></body></html>");
    publish::<acacia_ui::CompiledUiDocument>(project.path(), document_id, &original);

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
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path())
        .unwrap();
    renderer
        .set_world(&test_world(vec![sprite, canvas]))
        .unwrap();
    let capture = |renderer: &mut ViewportRenderer| {
        let pixels = renderer
            .capture_frame(
                acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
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
        .get_component::<acacia_ui::UICanvas>(entity)
        .unwrap()
        .document
        .clone();
    assert_eq!(document.state(), HandleState::Loaded);
    assert!(document.error().is_none());
    assert!(
        renderer
            .app
            .world
            .resource::<acacia_ui::UiDocumentStore>()
            .get(entity)
            .is_some()
    );
    assert!(
        renderer
            .app
            .world
            .resource::<acacia_ui::UiDocumentAssets>()
            .get(document_id)
            .is_none()
    );

    let revised =
        crate::test_ui_documents::compiled_bytes("<html><body><panel>second</panel></body></html>");
    publish::<acacia_ui::CompiledUiDocument>(project.path(), document_id, &revised);
    publish::<acacia_render2d::Sprite>(project.path(), sprite_id, &sprite_bytes(atlas_id, 2.0));
    renderer
        .refresh_imported_assets(&[sprite_id, document_id], &[])
        .unwrap();
    capture(&mut renderer);
    assert_eq!(document.get().unwrap().bytes(), revised);
    assert_eq!(
        renderer
            .app
            .world
            .resource::<AssetServer>()
            .get_handle::<acacia_render2d::Sprite>(sprite_id)
            .unwrap()
            .get()
            .unwrap()
            .pixels_per_unit,
        2.0
    );

    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    for id in [sprite_id, document_id] {
        write.remove_source_records(
            &acacia_asset::AssetKey::project(format!("assets/{id}.source")).unwrap(),
        );
    }
    write.commit().unwrap();
    renderer
        .refresh_imported_assets(&[], &[sprite_id, document_id])
        .unwrap();
    assert!(
        renderer
            .capture_frame(
                acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT
            )
            .is_err()
    );
    acacia_ui::systems::ui_canvas_sync_system(&mut renderer.app.world);
    assert_eq!(document.state(), HandleState::Missing);
    assert!(
        renderer
            .app
            .world
            .resource::<acacia_ui::UiDocumentStore>()
            .get(entity)
            .is_none()
    );

    publish::<acacia_ui::CompiledUiDocument>(project.path(), document_id, &original);
    publish::<acacia_render2d::Sprite>(project.path(), sprite_id, &sprite_bytes(atlas_id, 1.0));
    renderer
        .refresh_imported_assets(&[sprite_id, document_id], &[])
        .unwrap();
    capture(&mut renderer);
    assert_eq!(document.get().unwrap().bytes(), original);
}
