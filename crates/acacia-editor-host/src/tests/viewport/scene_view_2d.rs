//! The scene view shows 2D content in its 3D mode, and 3D content in its 2D
//! mode.

use acacia_editor::viewport::ViewportSurfaceKind;

use super::first_frame::{camera_and_sprite_world, publish_green_sprite};
use super::*;

/// A Camera2D far from the origin, and a one-unit green square at the
/// origin, which the Camera2D does not see.
fn far_camera2d_and_sprite_world(sprite_id: AssetId) -> NodeFile {
    let mut camera = node_2d(Uuid::new_v4(), [100.0, 100.0]);
    camera.components.insert(
        "Camera2D".into(),
        toml::from_str("Zoom = 1.0\nPriority = 0").unwrap(),
    );
    let mut sprite = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    sprite.components.insert(
        "SpriteRenderer".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "Sprite".into(),
            acacia_binary::Value::String(sprite_id.to_string()),
        )])),
    );
    test_world(vec![camera, sprite])
}

fn is_green(pixel: [u8; 4]) -> bool {
    pixel[1] > 150 && pixel[0] < 100 && pixel[2] < 100
}

fn is_red(pixel: [u8; 4]) -> bool {
    pixel[0] > 150 && pixel[1] < 100 && pixel[2] < 100
}

/// How many pixels of a `width`-wide frame match, and their bounds as
/// (x0, y0, x1, y1).
fn pixels_where(
    pixels: &[u8],
    width: usize,
    matches: fn([u8; 4]) -> bool,
) -> (usize, (usize, usize, usize, usize)) {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pixel)| matches(**pixel))
        .map(|(index, _)| (index % width, index / width))
        .fold(
            (0, (usize::MAX, usize::MAX, 0, 0)),
            |(count, (x0, y0, x1, y1)), (x, y)| {
                (
                    count + 1,
                    (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
                )
            },
        )
}

/// An unlit red cube of side `size` centred at the origin.
fn spawn_red_cube(renderer: &mut ViewportRenderer, size: f32) {
    let material = MaterialId(AssetId::new());
    renderer
        .app
        .world
        .get_resource_mut::<MaterialStore>()
        .expect("editor viewport registers a MaterialStore")
        .insert(
            material,
            UnlitMaterial {
                base_color: [1.0, 0.0, 0.0, 1.0],
                ..Default::default()
            },
        );
    let mesh = Handle::<Mesh>::new(AssetId::new());
    mesh.set_loading();
    mesh.set_loaded(cube_mesh());
    let cube = renderer.app.world.spawn();
    renderer.app.world.add_component(
        cube,
        MeshFilter3D {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    renderer.app.world.add_component(
        cube,
        MeshRenderer3D {
            material,
            ..Default::default()
        },
    );
    renderer.app.world.add_component(
        cube,
        GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(size),
        },
    );
}

/// The 3D view draws the sprites its camera sees in the world, whatever an
/// authored Camera2D sees.
#[test]
fn the_3d_view_draws_the_sprites_it_sees_while_a_camera2d_is_active() {
    let project = tempfile::tempdir().unwrap();
    let sprite_id = publish_green_sprite(project.path());
    let mut renderer = ViewportRenderer::new(64, 64);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return;
    }
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path())
        .unwrap();
    renderer.set_view_mode(ViewportViewMode::D3);
    renderer
        .set_world(&far_camera2d_and_sprite_world(sprite_id))
        .unwrap();

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();

    // The editor camera looks at the origin, where the square fills much of
    // the view.
    let (green, _) = pixels_where(&pixels, 64, is_green);
    assert!(
        green > 64 * 64 / 10,
        "the square at the origin should fill much of the view, but {green} pixels are green"
    );
}

/// The 2D view draws the 3D world through a camera matched to it, then the
/// 2D layer over it.
#[test]
fn the_2d_view_draws_the_3d_world_under_the_2d_layer() {
    let project = tempfile::tempdir().unwrap();
    let sprite_id = publish_green_sprite(project.path());
    let mut renderer = ViewportRenderer::new(64, 64);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return;
    }
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path())
        .unwrap();
    renderer
        .set_world(&camera_and_sprite_world(sprite_id))
        .unwrap();
    renderer.set_view_mode(ViewportViewMode::D2);
    spawn_red_cube(&mut renderer, 0.32);

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();

    // At zoom 1 and 100 pixels per unit the view spans 0.64 units: the cube
    // spans 16..48 each way, and the square x 40..56 and, with +y up, rows
    // 8..24, over the cube's top-right corner.
    assert_eq!(
        pixels_where(&pixels, 64, is_green),
        (16 * 16, (40, 8, 56, 24)),
        "the 2D layer should draw over the 3D world"
    );
    assert_eq!(
        pixels_where(&pixels, 64, is_red),
        (32 * 32 - 8 * 8, (16, 16, 48, 48)),
        "the 2D view should show the 3D world it covers"
    );
}

/// Writes a project manifest enabling `packages`.
fn write_manifest(project: &std::path::Path, packages: &[&str]) {
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            "[project]\nname = \"scene-view-2d\"\n[engine]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = [{enabled}]\n"
        ),
    )
    .unwrap();
}

/// The 2D view of a project enabling `packages`, showing the green square of
/// [`camera_and_sprite_world`] over a green background: the square's pixel
/// and the background's, or `None` without a GPU.
fn square_and_background(packages: &[&str]) -> Option<([u8; 4], [u8; 4])> {
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), packages);
    let sprite_id = publish_green_sprite(project.path());
    let mut renderer = ViewportRenderer::new(64, 64);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return None;
    }
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path())
        .unwrap();
    let mut world = camera_and_sprite_world(sprite_id);
    let camera = world
        .nodes
        .iter_mut()
        .find_map(|node| node.components.get_mut("Camera2D"))
        .unwrap();
    *camera = toml::from_str(
        "Zoom = 1.0\nBackgroundR = 0.0\nBackgroundG = 1.0\nBackgroundB = 0.0\n\
         BackgroundA = 1.0\nPriority = 0",
    )
    .unwrap();
    renderer.set_world(&world).unwrap();
    renderer.set_view_mode(ViewportViewMode::D2);

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let pixel = |x: usize, y: usize| pixels.as_chunks::<4>().0[y * 64 + x];
    // The square spans x 40..56 and rows 8..24.
    Some((pixel(48, 16), pixel(8, 56)))
}

/// A 2D-only player with post effects draws its 2D layer into `hdr`, which
/// its Camera2D's background clears, and tone-maps both. The scene view
/// draws the layer there too, so a square of the background's colour
/// matches it.
#[test]
fn a_2d_only_project_with_post_effects_tone_maps_its_2d_layer() {
    let Some((square, background)) = square_and_background(&["acacia-rendering2d", "acacia-post"])
    else {
        return;
    };
    assert!(
        square
            .iter()
            .zip(background)
            .all(|(a, b)| a.abs_diff(b) <= 2),
        "the square {square:?} should be tone-mapped as the background {background:?} is"
    );
}

/// A 2D player without post effects, and a 3D chain's Camera2D layer, draw
/// the 2D layer over what the tone map wrote, as the scene view does.
#[test]
fn other_projects_draw_their_2d_layer_over_the_tone_map() {
    for packages in [
        &["acacia-rendering2d"][..],
        &["acacia-rendering2d", "acacia-rendering3d"][..],
    ] {
        let Some((square, _)) = square_and_background(packages) else {
            return;
        };
        assert_eq!(square, [0, 255, 0, 255], "the square of {packages:?}");
    }
}

#[test]
fn a_2d_only_project_without_post_keeps_its_background_as_its_sprite_colour() {
    let Some((square, background)) = square_and_background(&["acacia-rendering2d"]) else {
        return;
    };
    assert_eq!(
        square,
        [0, 255, 0, 255],
        "the scene sprite must match the player colour"
    );
    assert_eq!(
        background, square,
        "a project without post must show the same authored colour in its background and sprite"
    );
}

fn no_post_scene() -> Option<(std::path::PathBuf, ViewportRenderer, NodeFile)> {
    let project = tempfile::tempdir().unwrap().keep();
    write_manifest(&project, &["acacia-rendering2d"]);
    let sprite = publish_green_sprite(&project);
    let mut renderer = ViewportRenderer::new(64, 64);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return None;
    }
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, &project).unwrap();
    let mut world = camera_and_sprite_world(sprite);
    *world.nodes.iter_mut().find_map(|node| node.components.get_mut("Camera2D")).unwrap() =
        toml::from_str("Zoom = 1.0\nBackgroundR = 0.0\nBackgroundG = 0.0\nBackgroundB = 1.0\nBackgroundA = 1.0\nPriority = 0").unwrap();
    renderer.set_world(&world).unwrap();
    renderer.set_view_mode(ViewportViewMode::D2);
    Some((project, renderer, world))
}

fn capture_scene(renderer: &mut ViewportRenderer, surface: ViewportSurfaceKind) -> Vec<u8> {
    renderer
        .capture_frame(surface, crate::render_coordinator::TEST_CAPTURE_TIMEOUT)
        .unwrap()
}

fn scene_pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    pixels.as_chunks::<4>().0[y * 64 + x]
}

#[test]
fn a_no_post_scene_view_switches_compositions_with_its_view_and_project() {
    let Some((project, mut renderer, world)) = no_post_scene() else {
        return;
    };
    spawn_red_cube(&mut renderer, 0.32);
    let direct = |renderer: &mut ViewportRenderer| {
        let pixels = capture_scene(renderer, ViewportSurfaceKind::EditorWorld);
        assert_eq!(scene_pixel(&pixels, 48, 16), [0, 255, 0, 255]);
        assert_eq!(scene_pixel(&pixels, 8, 56), [0, 0, 255, 255]);
        assert_eq!(pixels_where(&pixels, 64, is_red).0, 0);
    };
    direct(&mut renderer);
    renderer.set_view_mode(ViewportViewMode::D3);
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert!(
        pixels_where(&pixels, 64, is_red).0 > 10,
        "the 3D view must keep its mesh pipeline"
    );
    renderer.set_view_mode(ViewportViewMode::D2);
    direct(&mut renderer);
    renderer.reload_runtime_world(&world).unwrap();
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::RuntimeGameView);
    assert_eq!(scene_pixel(&pixels, 48, 16), [0, 255, 0, 255]);
    assert_eq!(scene_pixel(&pixels, 8, 56), [0, 0, 255, 255]);
    write_manifest(&project, &["acacia-rendering2d", "acacia-rendering3d"]);
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, &project).unwrap();
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert!(
        pixels_where(&pixels, 64, is_red).0 > 10,
        "a mixed project's 2D view must retain its meshes"
    );
    write_manifest(&project, &["acacia-rendering2d"]);
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, &project).unwrap();
    direct(&mut renderer);
}

#[test]
fn a_no_post_scene_view_keeps_authored_renderer_flags_in_either_setup_order() {
    use acacia_render::config::{FeatureConfig, PipelineConfig};
    let project = tempfile::tempdir().unwrap().keep();
    write_manifest(&project, &["acacia-rendering2d"]);
    let config = PipelineConfig {
        asset_type: Some("AcaciaRendererAsset2D".into()),
        rendering_path: None,
        isometric_angle: Some(30.0),
        features: vec![FeatureConfig {
            id: "acacia::sprites".into(),
            enabled: false,
            settings: acacia_binary::Table::new(),
        }],
    };
    for config_first in [false, true] {
        let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
        if config_first {
            renderer.apply_authored_renderer(&config).unwrap();
        }
        renderer.set_project_root(project.clone());
        if !config_first {
            renderer.apply_authored_renderer(&config).unwrap();
        }
        let renderers = renderer
            .app
            .world
            .resource::<acacia_render::CameraRenderers>();
        let pipeline = renderers
            .kind_pipeline(acacia_render::CameraSourceKind::Camera2D)
            .unwrap();
        let sprites = pipeline
            .feature_info()
            .into_iter()
            .find(|entry| entry.id == "acacia::sprites")
            .unwrap();
        assert!(
            !sprites.enabled,
            "the direct kind must retain authored participation"
        );
    }
}

#[test]
fn a_no_post_scene_view_draws_world_debug_overlays() {
    let Some((_, mut renderer, _)) = no_post_scene() else {
        return;
    };
    renderer
        .app
        .add_exclusive_system(acacia_ecs::Phase::PreRender, |world| {
            world
                .resource_mut::<acacia_render::ImmediateDrawQueue>()
                .push_overlay_triangle(
                    [-0.2, -0.2, 0.0],
                    [-0.1, -0.2, 0.0],
                    [-0.15, -0.1, 0.0],
                    [1.0, 1.0, 0.0, 1.0],
                );
        });
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert_eq!(
        scene_pixel(&pixels, 17, 47),
        [255, 255, 0, 255],
        "the direct scene view must retain debug overlays"
    );
}

#[test]
fn a_no_post_scene_view_draws_camera_ui_from_its_late_kind_pipeline() {
    let Some((_, mut renderer, _)) = no_post_scene() else {
        return;
    };
    let camera = renderer.active_runtime_camera2d().unwrap().0;
    let canvas = renderer.app.world.spawn();
    let bytes = crate::test_ui_documents::compiled_bytes(
        "<html><body style=\"margin:0;width:100%;height:100%;background-color:#ff0000;\"></body></html>",
    );
    let document = renderer
        .app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_ui::CompiledUiDocument>(AssetId::new(), &bytes);
    let mut ui = screen_camera_canvas(document, camera);
    ui.reference_resolution = [64.0, 64.0];
    ui.depth_test = true;
    renderer.app.world.add_component(canvas, ui);
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert_eq!(
        scene_pixel(&pixels, 32, 32),
        [255, 0, 0, 255],
        "the direct scene view must retain camera UI without scene depth"
    );
}
