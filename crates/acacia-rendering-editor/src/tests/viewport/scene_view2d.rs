//! The scene view shows 2D content in its 3D mode, and 3D content in its 2D
//! mode.

#[cfg(feature = "rendering3d-test-support")]
use acacia_core::{Quaternion, Vector3};
use acacia_editor::viewport::ViewportSurfaceKind;

use super::first_frame::{camera_and_sprite_world, publish_green_sprite};
use super::*;

/// A Camera2D far from the origin, and a one-unit green square at the
/// origin, which the Camera2D does not see.
pub fn far_camera2d_and_sprite_world(sprite_id: AssetId) -> NodeFile {
    let mut camera = node_2d(Uuid::new_v4(), [100.0, 100.0]);
    camera
        .components
        .insert("Camera2D".into(), toml::from_str("Zoom = 1.0\nPriority = 0").unwrap());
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

pub fn is_green(pixel: [u8; 4]) -> bool {
    pixel[1] > 150 && pixel[0] < 100 && pixel[2] < 100
}

pub fn is_red(pixel: [u8; 4]) -> bool {
    pixel[0] > 150 && pixel[1] < 100 && pixel[2] < 100
}

/// How many pixels of a `width`-wide frame match, and their bounds as
/// (x0, y0, x1, y1).
pub fn pixels_where(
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
            |(count, (x0, y0, x1, y1)), (x, y)| (count + 1, (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1))),
        )
}

/// An unlit cube of side `size` and `color` centred at the origin.
#[cfg(feature = "rendering3d-test-support")]
pub fn spawn_unlit_cube(renderer: &mut ViewportRenderer, size: f32, color: acacia_core::Color) {
    let material = MaterialId(AssetId::new());
    renderer
        .app
        .world
        .get_resource_mut::<MaterialStore>()
        .expect("editor viewport registers a MaterialStore")
        .insert(material, UnlitMaterial::default().with_base_color(color));
    let mesh = Handle::<Mesh>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&mesh);
    acacia_loader::engine::handle_set_loaded(&mesh, cube_mesh());
    let cube = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(cube, acacia_render3d::engine::mesh_filter_from_handle(mesh));
    renderer
        .app
        .world
        .add_component(cube, MeshRenderer::default().with_material(material.into()));
    renderer.app.world.add_component(
        cube,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::ZERO)
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::splat(size))
            .to_world(),
    );
}

/// Writes a project manifest enabling `packages`.
pub fn write_manifest(project: &std::path::Path, packages: &[&str]) {
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("scene-view-2d.acaprj"),
        format!(
            "[project]\n[engine]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = [{enabled}]\n"
        ),
    )
    .unwrap();
}

/// The 2D view of a project enabling `packages`, showing the green square of
/// [`camera_and_sprite_world`] over a green background: the square's pixel
/// and the background's, or `None` without a GPU.
pub fn square_and_background(packages: &[&str]) -> Option<([u8; 4], [u8; 4])> {
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), packages);
    let sprite_id = publish_green_sprite(project.path());
    let mut renderer = ViewportRenderer::new(64, 64);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return None;
    }
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    renderer
        .apply_authored_renderer(&acacia_loader::RendererManifest::default())
        .unwrap();
    let mut world = camera_and_sprite_world(sprite_id);
    let camera = world
        .nodes
        .iter_mut()
        .find_map(|node| node.components.get_mut("Camera2D"))
        .unwrap();
    *camera = toml::from_str(
        "Zoom = 1.0\nClearColorR = 0.0\nClearColorG = 1.0\nClearColorB = 0.0\n\
         ClearColorA = 1.0\nPriority = 0",
    )
    .unwrap();
    renderer.set_world(&world).unwrap();
    renderer.set_view_mode(ViewportViewMode::D2);

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let pixel = |x: usize, y: usize| pixels.as_chunks::<4>().0[y * 64 + x];
    // The square spans x 40..56 and rows 8..24.
    Some((pixel(48, 16), pixel(8, 56)))
}

pub fn no_post_scene() -> Option<(tempfile::TempDir, ViewportRenderer, NodeFile)> {
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), &["acacia-rendering2d"]);
    let sprite = publish_green_sprite(project.path());
    let mut renderer = ViewportRenderer::new(64, 64);
    if !gpu_ready_or_skip(renderer.gpu_ready()) {
        return None;
    }
    acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path()).unwrap();
    renderer
        .apply_authored_renderer(&acacia_loader::RendererManifest::default())
        .unwrap();
    let mut world = camera_and_sprite_world(sprite);
    *world
        .nodes
        .iter_mut()
        .find_map(|node| node.components.get_mut("Camera2D"))
        .unwrap() = toml::from_str(
        "Zoom = 1.0\nClearColorR = 0.0\nClearColorG = 0.0\nClearColorB = 1.0\nClearColorA = 1.0\nPriority = 0",
    )
    .unwrap();
    renderer.set_world(&world).unwrap();
    renderer.set_view_mode(ViewportViewMode::D2);
    Some((project, renderer, world))
}

pub fn capture_scene(renderer: &mut ViewportRenderer, surface: ViewportSurfaceKind) -> Vec<u8> {
    renderer
        .capture_frame(surface, acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT)
        .unwrap()
}

pub fn scene_pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
    pixels.as_chunks::<4>().0[y * 64 + x]
}
