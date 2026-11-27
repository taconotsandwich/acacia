use super::import_catalog::{publish, sprite_bytes};
use super::*;
use crate::game_view_metrics::RenderBufferMetrics;
use crate::render_coordinator::tick::{EditorFrameUpdate, EditorSurfaceMetrics};
use crate::render_coordinator::{
    RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS, VisibleRenderers,
};
use crate::viewport_input::ViewportInput;
use acacia_editor::dock::controller::DockState;
use acacia_editor::panels::ASSET_PREVIEW;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{AssetEntry, EditorState};
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_render2d::sprite_asset::StoredTextureAtlas;
use std::path::Path;
use std::time::{Duration, Instant};

const GREEN: [u8; 4] = [0, 255, 0, 255];

/// A one-unit sprite of a single green pixel, published to the project's
/// import store the way the importer would.
pub(super) fn publish_green_sprite(project: &Path) -> AssetId {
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
        &acacia_binary::binary_value::encode(&acacia_binary::to_value(atlas).unwrap()).unwrap(),
    );
    publish::<acacia_render2d::Sprite>(project, sprite_id, &sprite_bytes(atlas_id, 1.0));
    sprite_id
}

/// A Camera2D at the origin over a black background, and a 0.16-unit green
/// square centred at (0.16, 0.16).
pub(super) fn camera_and_sprite_world(sprite_id: AssetId) -> NodeFile {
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

fn camera_and_sprite_session(sprite_id: AssetId) -> EditorSession {
    let mut state = EditorState::default();
    state
        .load_world_document(
            "assets/worlds/main.acacia",
            camera_and_sprite_world(sprite_id),
        )
        .unwrap();
    EditorSession::from_state(state)
}

/// A session on `project` with `asset` selected in the Assets panel.
fn session_selecting(project: &Path, asset: AssetEntry) -> EditorSession {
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
fn asset_preview_render(
    project: &Path,
) -> Option<(RenderCoordinator, crate::viewport::PublishedFrames)> {
    let mut asset_preview = ViewportRenderer::new(1, 1);
    if !gpu_ready_or_skip(asset_preview.gpu_ready()) {
        return None;
    }
    crate::viewport_startup::configure_viewport_project_assets(&mut asset_preview, project)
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

fn tick(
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
fn green_pixels(pixels: &[u8], width: usize) -> (usize, (usize, usize, usize, usize)) {
    let green: Vec<(usize, usize)> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pixel)| pixel[1] > 200 && pixel[0] < 60 && pixel[2] < 60)
        .map(|(index, _)| (index % width, index / width))
        .collect();
    let bounds = green.iter().fold(
        (usize::MAX, usize::MAX, 0, 0),
        |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
    );
    (green.len(), bounds)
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
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(ViewportRenderer::new(1, 1)),
            game_view: Box::new(ViewportRenderer::new(1, 1)),
        }),
        VIEWPORT_SETTLE_FRAME_REQUESTS,
    );
    let dock = DockState::new();
    assert!(dock.is_viewport_visible());

    tick(&render, &mut session, &dock, None, None);
    tick(
        &render,
        &mut session,
        &dock,
        Some(RenderBufferMetrics::new(64, 64, 1.0)),
        None,
    );

    let (pixels, width, height) = render.capture_viewport(None, None, None).unwrap();
    assert_eq!((width, height), (64, 64));
    // At zoom 1 and 100 pixels per unit the square spans x 40..56 and, with
    // +y up, rows 8..24.
    assert_eq!(
        green_pixels(&pixels, 64),
        (16 * 16, (40, 8, 56, 24)),
        "the sprite should be drawn at the measured size's framing"
    );
    render.shutdown();
}

#[test]
fn the_asset_preview_frames_a_2d_prefab_only_once_its_size_is_known() {
    let project = tempfile::tempdir().unwrap();
    let sprite_id = publish_green_sprite(project.path());
    let prefab = "assets/prefabs/marker.acacia";
    std::fs::create_dir_all(project.path().join("assets/prefabs")).unwrap();
    acacia_node::write_node_file(
        &project.path().join(prefab),
        &camera_and_sprite_world(sprite_id),
    )
    .unwrap();
    let mut session = session_selecting(
        project.path(),
        AssetEntry::new("marker", "marker", "acacia.node.nodeasset", prefab),
    );
    let Some((render, published)) = asset_preview_render(project.path()) else {
        return;
    };
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);
    assert!(dock.is_asset_preview_visible());

    let unmeasured = tick(&render, &mut session, &dock, None, None);
    assert!(
        unmeasured.surfaces.asset_preview_frame.is_none(),
        "the Asset Preview drew before the frontend reported its size"
    );
    assert_eq!(render.asset_preview_size(), (1, 1));

    // A frame may be drawn before the sprite has loaded, so tick until one
    // with the sprite in it arrives.
    let gpu = crate::viewport_world::shared_test_gpu().expect("the renderers run on a GPU");
    let measured = Some(RenderBufferMetrics::new(64, 64, 1.0));
    let deadline = Instant::now() + crate::render_coordinator::TEST_CAPTURE_TIMEOUT;
    let mut pixels = Vec::new();
    while Instant::now() < deadline {
        let update = tick(&render, &mut session, &dock, None, measured);
        if let Some(frame) = update.surfaces.asset_preview_frame {
            assert_eq!((frame.width, frame.height), (64, 64));
            let frames = published
                .consumer()
                .expect("the Asset Preview published its frames");
            pixels = super::texture_presentation::read_back(&gpu, &frames).1;
            if green_pixels(&pixels, 64).0 > 0 {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    // The same framing as the Viewport's: 100 pixels per unit at zoom 1.
    assert_eq!(
        green_pixels(&pixels, 64),
        (16 * 16, (40, 8, 56, 24)),
        "the preview should frame the prefab at the measured size"
    );
    render.shutdown();
}

#[test]
fn a_ui_document_asset_preview_draws_at_its_own_size_before_it_is_measured() {
    let project = tempfile::tempdir().unwrap();
    let markup = "<html><body><panel>ready</panel></body></html>";
    let document_id = AssetId::new();
    publish::<acacia_ui::CompiledUiDocument>(
        project.path(),
        document_id,
        &crate::test_ui_documents::compiled_bytes(markup),
    );
    std::fs::create_dir_all(project.path().join("assets/ui")).unwrap();
    std::fs::write(project.path().join("assets/ui/hud.html"), markup).unwrap();
    let mut session = session_selecting(
        project.path(),
        AssetEntry::new(
            document_id.to_string(),
            "hud",
            "acacia.uicore.compileduidocument",
            "assets/ui/hud.html",
        ),
    );
    let Some((render, _)) = asset_preview_render(project.path()) else {
        return;
    };
    let mut dock = DockState::new();
    dock.select_panel(ASSET_PREVIEW);

    let update = tick(&render, &mut session, &dock, None, None);
    assert_eq!(update.surfaces.asset_preview_error, None);
    let frame = update
        .surfaces
        .asset_preview_frame
        .expect("a UIDocument preview renders at its own size");
    let size = (frame.width, frame.height);
    assert_eq!(frame.kind, ViewportSurfaceKind::RuntimeGameView);
    assert_ne!(size, (1, 1));
    assert_eq!(render.asset_preview_size(), size);
    render.shutdown();
}
