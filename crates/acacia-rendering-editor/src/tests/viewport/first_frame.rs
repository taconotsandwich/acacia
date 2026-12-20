#[cfg(feature = "rendering2d-test-support")]
use super::import_catalog::{publish, sprite_bytes};
use super::*;
use acacia_editor::dock::controller::DockState;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{AssetEntry, EditorState};
use acacia_editor_host::game_view_metrics::RenderBufferMetrics;
use acacia_editor_host::render_coordinator::tick::{EditorFrameUpdate, EditorSurfaceMetrics};
use acacia_editor_host::render_coordinator::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS, VisibleRenderers};
use acacia_editor_host::viewport_input::ViewportInput;
#[cfg(feature = "rendering2d-test-support")]
use acacia_render2d::sprite_asset::StoredTextureAtlas;
use std::path::Path;
use std::time::Instant;

pub const GREEN: [u8; 4] = [0, 255, 0, 255];

/// A one-unit sprite of a single green pixel, published to the project's
/// import store the way the importer would.
#[cfg(feature = "rendering2d-test-support")]
pub fn publish_green_sprite(project: &Path) -> AssetId {
    let (texture_id, atlas_id, sprite_id) = (AssetId::new(), AssetId::new(), AssetId::new());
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
        &acacia_binary::binary_value::encode(&acacia_binary::to_value(atlas).unwrap()).unwrap(),
    );
    publish::<acacia_render2d::Sprite>(project, sprite_id, &sprite_bytes(atlas_id, 1.0));
    sprite_id
}

/// A Camera2D at the origin over a black background, and a 0.16-unit green
/// square centred at (0.16, 0.16).
#[cfg(feature = "rendering2d-test-support")]
pub fn camera_and_sprite_world(sprite_id: AssetId) -> NodeFile {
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
    test_world(vec![camera, sprite])
}

#[cfg(feature = "rendering2d-test-support")]
pub fn camera_and_sprite_session(sprite_id: AssetId) -> EditorSession {
    let mut state = EditorState::default();
    state
        .load_world_document("assets/worlds/main.acacia", camera_and_sprite_world(sprite_id))
        .unwrap();
    EditorSession::from_state(state)
}

/// A session on `project` with `asset` selected in the Assets panel.
pub fn session_selecting(project: &Path, asset: AssetEntry) -> EditorSession {
    let id = asset.id.clone();
    let mut state = EditorState::default();
    state.set_project("first-frame", project.display().to_string(), "");
    state.set_assets(vec![asset]);
    state.select_asset(&id);
    EditorSession::from_state(state)
}

/// Renderers as the editor starts them, at a 1x1 placeholder, with the Asset
/// Preview's reading `project`'s import store. None when no GPU is available.
/// The renderers, and where the Asset Preview publishes the frames it shows.
pub fn asset_preview_render(project: &Path) -> Option<(RenderCoordinator, crate::viewport::PublishedFrames)> {
    let mut asset_preview = ViewportRenderer::new(1, 1);
    if !gpu_ready_or_skip(asset_preview.gpu_ready()) {
        return None;
    }
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut asset_preview, project).unwrap();
    asset_preview
        .apply_authored_renderer(&acacia_loader::RendererManifest::default())
        .unwrap();
    let frames = asset_preview.published_frames();
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(ViewportRenderer::new(1, 1)),
            asset_preview: Box::new(asset_preview),
            game_view: Box::new(ViewportRenderer::new(1, 1)),
        }),
        VIEWPORT_SETTLE_FRAME_REQUESTS,
    );
    Some((render, frames))
}

pub fn tick(
    render: &RenderCoordinator,
    session: &mut EditorSession,
    dock: &DockState,
    world: Option<RenderBufferMetrics>,
    asset_preview: Option<RenderBufferMetrics>,
) -> EditorFrameUpdate {
    let published = session.publish_snapshot();
    render.tick_visible(
        session,
        &published,
        dock,
        &ViewportInput::default(),
        EditorSurfaceMetrics {
            world,
            asset_preview,
            game_view: None,
        },
        Instant::now(),
    )
}

/// How many pixels of a `width`-wide frame are green, and their bounds as
/// (x0, y0, x1, y1).
pub fn green_pixels(pixels: &[u8], width: usize) -> (usize, (usize, usize, usize, usize)) {
    let green: Vec<(usize, usize)> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel[1] > 200 && pixel[0] < 60 && pixel[2] < 60)
        .map(|(index, _)| (index % width, index / width))
        .collect();
    let bounds = green
        .iter()
        .fold((usize::MAX, usize::MAX, 0, 0), |(x0, y0, x1, y1), &(x, y)| {
            (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1))
        });
    (green.len(), bounds)
}
