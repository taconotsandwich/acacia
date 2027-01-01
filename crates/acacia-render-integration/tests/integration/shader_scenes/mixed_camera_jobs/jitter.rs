//! A Camera3D drawn with a pipeline that resolves over frames moves its
//! image by the sub-pixel jitter of each frame, and holds it still without.

use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Quaternion, Vector3};
use std::f32::consts::PI;

use acacia_app::App;
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::AcaciaRenderer;
use acacia_render::jitter::{jitter_phase_count, jitter_pixels};
use acacia_render3d::{Camera3D, CameraLens, MaterialId, MeshFilter, MeshRenderer, ProjectionType};
use acacia_shader_test_support::ResolveFeature;
use glam::{Quat, Vec2};

use super::{SIZE, bare_mixed_app_with, loaded, render};

pub(crate) fn look_orthographically(app: &mut App, camera3d: Entity) {
    let half = 32.0;
    let mut view = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
    view.set_projection_type(ProjectionType::Orthographic {
        left: -half,
        right: half,
        bottom: -half,
        top: half,
    });
    let lens = view.lens();
    view.set_lens(CameraLens {
        near_clip: 0.1,
        far_clip: 1000.0,
        ..lens
    });
    *app.world.get_component_mut::<WorldTransform3D>(camera3d).unwrap() = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(0.0, 0.0, 111.0))
        .with_local_rotation(Quat::from_rotation_y(PI).to_script())
        .with_local_scale(Vector3::ONE)
        .to_world();
}

/// Where the blue quad's left and top edges fall on the game view, in pixels
/// from its top left corner: just left of the centre of column 20 and just
/// above the centre of row 20, so a jitter of a few tenths of a pixel moves
/// each edge across that centre or not.
const EDGE: Vec2 = Vec2::new(20.45, 20.39);

/// Spawn an unlit blue quad whose left and top edges fall on [`EDGE`] and
/// which covers the game view right of and below them.
fn spawn_blue_quad(app: &mut App) {
    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material,
        UnlitMaterial::default().with_base_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0)),
    );
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    let quad = app.world.spawn();
    app.world.add_component(
        quad,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(quad, MeshRenderer::default().with_material(material.into()));
    // World x = pixel x - 32 and world y = 32 - pixel y; the unit cube is
    // centred on its position.
    let side = SIZE as f32;
    let left = EDGE.x - side / 2.0;
    let top = side / 2.0 - EDGE.y;
    app.world.add_component(
        quad,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(left + side / 2.0, top - side / 2.0, 10.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::new(side, side, 1.0))
            .to_world(),
    );
}

/// Whether the pixel at `column` and `row` is the quad's blue rather than
/// the clear's red.
fn is_blue(pixels: &[u8], column: u32, row: u32) -> bool {
    let start = ((row * SIZE + column) * 4) as usize;
    pixels[start + 2] > pixels[start]
}

#[test]
fn a_camera3d_moves_its_image_by_the_jitter_of_each_frame_of_its_history() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d) = bare_mixed_app_with(&gpu, false, &[]);
    look_orthographically(&mut app, camera3d);
    spawn_blue_quad(&mut app);
    {
        // Filters that blend a pixel with its neighbours would blur the
        // edges this test reads.
        let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
        pipeline.set_feature_enabled("acacia::anti_aliasing", false);
        pipeline.set_feature_enabled("acacia::bloom", false);
    }
    let check = |app: &mut App, gpu: &GpuDevice, frame: u64, jitter: Vec2| {
        let pixels = render(app, &target, gpu);
        let edge = EDGE + jitter;
        // The quad covers a pixel whose centre lies right of and below its
        // moved edges.
        let want = (20.5 > edge.x, 20.5 > edge.y);
        let got = (is_blue(&pixels, 20, 40), is_blue(&pixels, 40, 20));
        assert_eq!(
            got, want,
            "frame {frame} with a jitter of {jitter} pixels: got (column 20 blue, row 20 blue) \
             {got:?}, want {want:?}"
        );
        pixels
    };

    // Drawn with no feature that resolves over frames, the view holds still.
    let still = check(&mut app, &gpu, 0, Vec2::ZERO);
    for frame in 1..3 {
        let pixels = check(&mut app, &gpu, frame, Vec2::ZERO);
        assert!(pixels == still, "frame {frame} moved without a jitter");
    }

    // With one, every later frame of the view's history moves the image by
    // that frame's jitter, through each of its phases. Five of the eight
    // move an edge across a pixel centre.
    app.world
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(ResolveFeature));
    let phases = jitter_phase_count((SIZE, SIZE), (SIZE, SIZE));
    for frame in 3..=3 + u64::from(phases) {
        check(&mut app, &gpu, frame, jitter_pixels(frame, phases));
    }
}
