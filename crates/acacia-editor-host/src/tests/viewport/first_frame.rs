use super::import_catalog::{publish, sprite_bytes};
use super::*;
use crate::game_view_metrics::RenderBufferMetrics;
use crate::render_coordinator::tick::EditorSurfaceMetrics;
use crate::render_coordinator::{
    RenderCoordinator, VisibleRenderers, VIEWPORT_SETTLE_FRAME_REQUESTS,
};
use crate::viewport_input::ViewportInput;
use acacia_editor::dock::controller::DockState;
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorState;
use acacia_render2d::sprite_asset::StoredTextureAtlas;
use std::path::Path;
use std::time::Instant;

const GREEN: [u8; 4] = [0, 255, 0, 255];

/// A one-unit sprite of a single green pixel, published to the project's
/// import store the way the importer would.
fn publish_green_sprite(project: &Path) -> AssetId {
    let (texture_id, atlas_id, sprite_id) = (AssetId::new(), AssetId::new(), AssetId::new());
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
    image.extend_from_slice(&GREEN);
    publish::<acacia_image::Texture>(project, texture_id, &image);
    let atlas = StoredTextureAtlas {
        texture: texture_id,
        width: 1,
        height: 1,
        key: "first-frame".into(),
        sprites: vec![],
        filter_mode: Default::default(),
        alpha_mode: Default::default(),
    };
    publish::<acacia_render2d::TextureAtlas>(
        project,
        atlas_id,
        &acacia_binary::binary_value::encode(&acacia_binary::to_value(atlas).unwrap()),
    );
    publish::<acacia_render2d::Sprite>(project, sprite_id, &sprite_bytes(atlas_id, 1.0));
    sprite_id
}

/// A Camera2D at the origin over a black background, and a 0.16-unit green
/// square centred at (0.16, 0.16).
fn camera_and_sprite_session(sprite_id: AssetId) -> EditorSession {
    let mut camera = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    camera.components.insert(
        "Camera2D".into(),
        toml::from_str(
            "Zoom = 1.0\nBackgroundR = 0.0\nBackgroundG = 0.0\nBackgroundB = 0.0\n\
             BackgroundA = 1.0\nPriority = 0",
        )
        .unwrap(),
    );
    let mut sprite = node_2d(Uuid::new_v4(), [0.16, 0.16]);
    sprite.transform_2d.as_mut().unwrap().scale = [0.16, 0.16];
    sprite.components.insert(
        "SpriteRenderer".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Sprite".into(),
            acacia_binary::Value::String(sprite_id.to_string()),
        )])),
    );
    let mut state = EditorState::default();
    state.load_world_document(
        "assets/worlds/main.acacia",
        test_world(vec![camera, sprite]),
    );
    EditorSession::from_state(state)
}

fn tick(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
    world: Option<RenderBufferMetrics>,
) {
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world,
            asset_preview: None,
            game_view: None,
        },
        Instant::now(),
    );
}

#[test]
fn the_2d_view_frames_the_world_at_its_measured_size() {
    let project = tempfile::tempdir().unwrap();
    let sprite_id = publish_green_sprite(project.path());
    let mut session = camera_and_sprite_session(sprite_id);
    // The editor's renderers start at a 1x1 placeholder; the frontend reports
    // the real size some ticks later.
    let mut viewport = ViewportRenderer::new(1, 1);
    if !gpu_ready_or_skip(viewport.gpu_ready()) {
        return;
    }
    crate::viewport_startup::configure_viewport_project_assets(&mut viewport, project.path())
        .unwrap();
    let render = RenderCoordinator::new(
        VisibleRenderers {
            viewport,
            asset_preview: ViewportRenderer::new(1, 1),
            game_view: ViewportRenderer::new(1, 1),
        },
        VIEWPORT_SETTLE_FRAME_REQUESTS,
    );
    let dock = DockState::new();
    assert!(dock.is_viewport_visible());

    tick(&render, &mut session, &dock, None);
    tick(
        &render,
        &mut session,
        &dock,
        Some(RenderBufferMetrics::new(64, 64, 1.0)),
    );

    let (pixels, width, height) = render.capture_viewport(None, None, None).unwrap();
    assert_eq!((width, height), (64, 64));
    // At zoom 1 and 100 pixels per unit the square spans x 40..56 and, with
    // +y up, rows 8..24.
    let green: Vec<(usize, usize)> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel[1] > 200 && pixel[0] < 60 && pixel[2] < 60)
        .map(|(index, _)| (index % 64, index / 64))
        .collect();
    let bounds = green.iter().fold(
        (usize::MAX, usize::MAX, 0, 0),
        |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
    );
    assert_eq!(
        (green.len(), bounds),
        (16 * 16, (40, 8, 56, 24)),
        "the sprite should be drawn at the measured size's framing"
    );
    render.shutdown();
}
