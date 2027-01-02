//! A Camera3D whose effects name depth of field blurs what lies off the
//! plane its lens focuses on, and leaves what lies on it sharp; it spreads
//! what it blurs into the shape of its lens's blades.

use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Quaternion, Vector3};
use acacia_zone::engine::ZoneProfileHandle;
use std::f32::consts::{FRAC_PI_3, PI};

use acacia_app::App;
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_material::{Material, MaterialStore, PbrMaterial, UnlitMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_post::{AcaciaDepthOfFieldFeature, DepthOfFieldConfig};
use acacia_render::{AcaciaRenderer, CameraRenderOverrides, CameraViewport, FrameTarget, RenderTargetSettings};
use acacia_render3d::{Camera3D, CameraLens, MaterialId, MeshFilter, MeshRenderer, ProjectionType};
use glam::{Quat, Vec3};

use super::{Pixel, SIZE, composed_mixed_app, loaded, pixel, render, unlit_blue};

/// The columns of the middle row the test reads: far left of the plane's
/// edge, either side of it, and far right of it.
const COLUMNS: [u32; 4] = [4, 31, 32, 60];
/// The same columns in each half of a split screen.
const HALF_COLUMNS: [[u32; 4]; 2] = [[2, 15, 16, 29], [34, 47, 48, 61]];

/// Look at z = 0 from z = 2 through a 60 degree view of `aspect`, which a
/// lens on the default 24 mm sensor frames at a focal length of 20.8 mm.
fn look_at_z0_from_z2(app: &mut App, camera3d: Entity, aspect: f32) {
    let mut view = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
    view.set_projection_type(ProjectionType::Perspective);
    view.set_aspect(aspect).unwrap();
    let lens = view.lens();
    view.set_lens(
        lens.with_field_of_view(FRAC_PI_3)
            .with_near_clip(0.1)
            .with_far_clip(1000.0),
    )
    .unwrap();
    *app.world.get_component_mut::<WorldTransform3D>(camera3d).unwrap() = at_z2();
}

fn at_z2() -> WorldTransform3D {
    acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(0.0, 0.0, 2.0))
        .with_local_rotation(Quat::from_rotation_y(PI).to_script())
        .with_local_scale(Vector3::ONE)
        .to_world()
}

/// Spawn a box of `material`, centred at `position`, `size` across.
fn spawn_box(app: &mut App, material: impl Material, position: Vec3, size: Vec3) {
    let id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(id, material);
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(entity, MeshRenderer::default().with_material(id.into()));
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(size.to_script())
            .to_world(),
    );
}

/// Spawn a thin unlit blue plane at z = 0 whose right edge, at x = 0, splits
/// the view down the middle.
fn spawn_blue_plane(app: &mut App) {
    spawn_box(app, unlit_blue(), Vec3::new(-2.0, 0.0, 0.0), Vec3::new(4.0, 4.0, 0.01));
}

/// Give `camera3d` depth-of-field override state `dof_enabled` and an f/1 lens
/// focused at `focus_distance`.
fn set_lens(app: &mut App, camera3d: Entity, dof_enabled: bool, focus_distance: f32) {
    app.world
        .register_component::<CameraRenderOverrides>("CameraRenderOverrides");
    let mut overrides = app
        .world
        .get_component::<CameraRenderOverrides>(camera3d)
        .map(|c| c.clone())
        .unwrap_or_default();
    if dof_enabled {
        overrides.set_feature_enabled("acacia::depth_of_field", true);
        app.world.add_component(camera3d, overrides);
    } else {
        overrides.clear_feature_enabled("acacia::depth_of_field");
        if overrides.is_empty() {
            app.world.remove_component::<CameraRenderOverrides>(camera3d);
        } else {
            app.world.add_component(camera3d, overrides);
        }
    }
    let mut camera = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
    let mut lens = camera.lens();
    lens.aperture = 1.0;
    lens.focus_distance = focus_distance;
    camera.set_lens(lens).unwrap();
}

/// Leave out the filters that blend a pixel with its neighbours, which would
/// blur what these tests read, and blur by at most `max_blur_radius` of the
/// view height.
fn add_depth_of_field(app: &mut App, max_blur_radius: f32) {
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    pipeline.set_feature_enabled("acacia::anti_aliasing", false);
    pipeline.set_feature_enabled("acacia::bloom", false);
    pipeline.add_feature(Box::new(AcaciaDepthOfFieldFeature::with_config(DepthOfFieldConfig {
        max_blur_radius,
    })));
}

/// Whether `got` mixes the plane's blue and the red behind it.
fn mixes_blue_and_red(got: [u8; 4]) -> bool {
    got[3] == 255 && got[0] >= 48 && got[2] >= 48
}

/// Whether the four `COLUMNS` read show the plane's edge blurred, or sharp.
fn shows_edge(got: [[u8; 4]; 4], blurred: bool) -> bool {
    let [left, edge_left, edge_right, right] = got;
    let edge = if blurred {
        mixes_blue_and_red(edge_left) && mixes_blue_and_red(edge_right)
    } else {
        Pixel::Bluish.matches(edge_left) && Pixel::Reddish.matches(edge_right)
    };
    Pixel::Bluish.matches(left) && edge && Pixel::Reddish.matches(right)
}

/// Check the blur at `samples` samples per pixel, drawing the view at
/// `scale` of the output's size.
fn check_depth_of_field(gpu: &GpuDevice, samples: u32, scale: f32) {
    let (mut app, target, camera3d) = composed_mixed_app(gpu, false, &[], true, samples);
    app.world.resource_mut::<RenderTargetSettings>().render_scale = scale;
    let config = format!("{samples}x at render scale {scale}");
    look_at_z0_from_z2(&mut app, camera3d, 1.0);
    spawn_blue_plane(&mut app);
    add_depth_of_field(&mut app, 0.1);

    // Without the effect the edge is sharp, whatever the lens.
    set_lens(&mut app, camera3d, false, 0.1);
    let sharp = render(&mut app, &target, gpu);
    let got = COLUMNS.map(|x| pixel(&sharp, x));
    assert!(
        shows_edge(got, false),
        "got {got:?} at {config} without depth of field, want bluish, bluish, \
         reddish, reddish"
    );

    // Focused on the plane, the lens blurs the clear far behind it by under
    // half a pixel, which leaves the view as it was.
    set_lens(&mut app, camera3d, true, 2.0);
    let focused = render(&mut app, &target, gpu);
    assert!(
        focused == sharp,
        "a lens focused on the plane changed the view at {config}"
    );

    // Focused at 10 cm, it blurs the plane and the clear by the largest
    // radius, a tenth of the view or 6.4 output pixels at any scale: the edge
    // mixes the two, and what lies further from it keeps its colour.
    set_lens(&mut app, camera3d, true, 0.1);
    let blurred = render(&mut app, &target, gpu);
    let got = COLUMNS.map(|x| pixel(&blurred, x));
    assert!(
        shows_edge(got, true),
        "got {got:?} at {config} focused at 10 cm, want bluish, two mixes of blue \
         and red, then reddish"
    );

    check_split_screen(&mut app, &target, gpu, camera3d, &config);
}

/// Split the screen between `camera3d` on the left and a camera with the
/// same lens on the right, and check that each half blurs only when its own
/// camera's effects name depth of field.
fn check_split_screen(app: &mut App, target: &FrameTarget, gpu: &GpuDevice, camera3d: Entity, config: &str) {
    // A camera whose viewport leaves part of the window out clears no
    // colour, so a red wall far behind the plane stands in for the clear.
    let red = UnlitMaterial::default().with_base_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0));
    spawn_box(app, red, Vec3::new(0.0, 0.0, -20.0), Vec3::new(100.0, 100.0, 0.01));
    let half = |x| CameraViewport {
        x,
        width: 0.5,
        ..CameraViewport::FULL
    };
    look_at_z0_from_z2(app, camera3d, 0.5);
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .set_viewport(half(0.0))
        .expect("valid viewport");
    let camera = app.world.get_component::<Camera3D>(camera3d).unwrap().clone();
    let right = app.world.spawn();
    app.world.add_component(
        right,
        camera
            .with_priority(1)
            .with_viewport(half(0.5))
            .expect("valid viewport"),
    );
    app.world.add_component(right, at_z2());

    for dof_pair in [[true, false], [false, true]] {
        set_lens(app, camera3d, dof_pair[0], 0.1);
        set_lens(app, right, dof_pair[1], 0.1);
        let pixels = render(app, target, gpu);
        for (side, (columns, blurred)) in ["left", "right"]
            .into_iter()
            .zip(HALF_COLUMNS.into_iter().zip(dof_pair))
        {
            let got = columns.map(|x| pixel(&pixels, x));
            assert!(
                shows_edge(got, blurred),
                "got {got:?} on the {side} half of a split screen at {config}, \
                 want its edge {}",
                if blurred { "blurred" } else { "sharp" }
            );
        }
    }

    set_lens(app, camera3d, true, 0.1);
    set_lens(app, right, true, 0.1);
    let features = app
        .world
        .resource::<AcaciaRenderer>()
        .feature_info()
        .into_iter()
        .map(|feature| (feature.id, feature.enabled))
        .collect::<Vec<_>>();
    for suppressed in [camera3d, right] {
        app.world.insert_resource(acacia_post::CameraEffectAvailability {
            camera: suppressed,
            enabled: false,
        });
        let pixels = render(app, target, gpu);
        for (camera, columns) in [camera3d, right].into_iter().zip(HALF_COLUMNS) {
            let got = columns.map(|x| pixel(&pixels, x));
            assert!(
                shows_edge(got, camera != suppressed),
                "view gate changed another output at {config}: {got:?}"
            );
            assert_eq!(
                app.world
                    .get_component::<CameraRenderOverrides>(camera)
                    .unwrap()
                    .feature_enabled("acacia::depth_of_field"),
                Some(true)
            );
        }
    }
    app.world.remove_resource::<acacia_post::CameraEffectAvailability>();
    assert_eq!(
        app.world
            .resource::<AcaciaRenderer>()
            .feature_info()
            .into_iter()
            .map(|feature| (feature.id, feature.enabled))
            .collect::<Vec<_>>(),
        features
    );
}

#[test]
fn a_camera3d_blurs_what_its_lens_leaves_out_of_focus() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for scale in [1.0, 0.75] {
        check_depth_of_field(&gpu, 1, scale);
    }
}

#[test]
fn a_camera3d_blurs_what_its_lens_leaves_out_of_focus_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for scale in [1.0, 0.75] {
        check_depth_of_field(&gpu, 4, scale);
    }
}

/// The columns 6.5 pixels left and right of the view's middle.
const SIDE_COLUMNS: [u32; 2] = [SIZE / 2 - 7, SIZE / 2 + 6];

/// How tall a blurred highlight stands in each of [`SIDE_COLUMNS`]: the
/// rows from the highest pixel of the column that its blue leaves no longer
/// reddish to the lowest.
fn highlight_heights(pixels: &[u8]) -> [u32; 2] {
    SIDE_COLUMNS.map(|x| {
        let lit = |y: &u32| {
            let start = ((y * SIZE + x) * 4) as usize;
            let got: [u8; 4] = pixels[start..start + 4].try_into().unwrap();
            !Pixel::Reddish.matches(got)
        };
        let top = (0..SIZE).find(lit);
        let bottom = (0..SIZE).rev().find(lit);
        top.zip(bottom).map_or(0, |(top, bottom)| bottom + 1 - top)
    })
}

#[test]
fn a_camera3d_spreads_highlights_out_of_focus_into_the_shape_of_its_lens_blades() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera3d) = composed_mixed_app(&gpu, false, &[], true, 1);
    look_at_z0_from_z2(&mut app, camera3d, 1.0);
    // A blue point two pixels across, far brighter than white, in the middle
    // of the view.
    let highlight = PbrMaterial::default()
        .with_base_color(acacia_core::Color::BLACK)
        .with_emissive_color([0.0, 0.0, 1.0])
        .with_emissive_strength(50_000.0 / super::emissive::default_pre_exposure());
    spawn_box(&mut app, highlight, Vec3::ZERO, Vec3::new(0.072, 0.072, 0.01));
    // A blur wider than a renderer's settings allow, a radius of 19 pixels,
    // so its shape spans enough of the view to read.
    add_depth_of_field(&mut app, 0.3);
    set_lens(&mut app, camera3d, true, 0.03);
    let mut heights = |blade_rotation: f32, blade_curvature: f32| {
        let mut camera = app.world.get_component_mut::<Camera3D>(camera3d).unwrap();
        let mut lens = camera.lens();
        lens.blade_count = 3;
        lens.blade_rotation = blade_rotation.to_radians();
        lens.blade_curvature = blade_curvature;
        camera.set_lens(lens).unwrap();
        highlight_heights(&render(&mut app, &target, &gpu))
    };

    // Three blades spread the point into a triangle. With a corner straight
    // up, it stands as tall left of its middle as right of it.
    let [left, right] = heights(0.0, 0.0);
    assert!(
        left.abs_diff(right) <= 3,
        "a triangle pointing up stands {left} pixels tall left of its middle and {right} right"
    );
    // Turned a quarter turn anticlockwise, the corner points left and the
    // flat side opposite it faces right: 6.5 pixels out, the triangle stands
    // about 18 pixels tall towards its corner and 29 towards its flat side,
    // where a disc of the same radius stands about 32 tall either way.
    let [left, right] = heights(90.0, 0.0);
    assert!(
        right >= left + 6,
        "a triangle pointing left stands {left} pixels tall left of its middle and {right} right"
    );
    let [left, right] = heights(-90.0, 0.0);
    assert!(
        left >= right + 6,
        "a triangle pointing right stands {left} pixels tall left of its middle and {right} right"
    );
    // Blades curved all the way to a circle spread the point round, however
    // few they are and whichever way they are turned.
    let [left, right] = heights(90.0, 1.0);
    assert!(
        left.abs_diff(right) <= 3 && left >= 28,
        "a disc stands {left} pixels tall left of its middle and {right} right"
    );
}

#[test]
fn zones_enable_and_cap_depth_of_field_for_each_camera_layer() {
    use acacia_core::SettingOverride;
    use acacia_post::DepthOfFieldOverride;
    use acacia_zone::engine::insert_zone_override;
    use acacia_zone::{Zone3D, ZoneProfile};
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        let (mut app, target, camera) = composed_mixed_app(&gpu, false, &[], true, samples);
        look_at_z0_from_z2(&mut app, camera, 1.0);
        spawn_blue_plane(&mut app);
        add_depth_of_field(&mut app, 0.1);
        set_lens(&mut app, camera, false, 0.1);
        acacia_zone::engine::install_zones(&mut app.world);
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        let binding = app
            .world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register::<DepthOfFieldOverride>()
            .unwrap();
        let zone = app.world.spawn();
        let profile = |radius| {
            let mut depth_of_field = DepthOfFieldOverride::default();
            depth_of_field.enabled = SettingOverride::set(true);
            depth_of_field.max_blur_radius = SettingOverride::set(radius);
            let mut profile = ZoneProfile::default();
            insert_zone_override(&mut profile, &binding, depth_of_field).unwrap();
            profile
        };
        app.world
            .add_component(zone, Zone3D::default().with_profile_handle(loaded(profile(0.1))));
        app.world.add_component(zone, WorldTransform3D::default());
        let blurred = render(&mut app, &target, &gpu);
        assert!(
            shows_edge(COLUMNS.map(|x| pixel(&blurred, x)), true),
            "the zone enables depth of field at {samples}x"
        );
        app.world
            .get_component_mut::<Camera3D>(camera)
            .unwrap()
            .set_zone_layers(acacia_zone::ZoneLayerMask::new(2));
        let outside = render(&mut app, &target, &gpu);
        assert!(
            shows_edge(COLUMNS.map(|x| pixel(&outside, x)), false),
            "the other layer remains sharp at {samples}x"
        );
        app.world
            .get_component_mut::<Camera3D>(camera)
            .unwrap()
            .set_zone_layers(acacia_zone::ZoneLayerMask::new(1));
        app.world
            .get_component_mut::<Zone3D>(zone)
            .unwrap()
            .set_profile_handle(loaded(profile(0.0)));
        let capped = render(&mut app, &target, &gpu);
        assert_eq!(outside, capped, "a zero zone radius removes the blur");
    }
}
