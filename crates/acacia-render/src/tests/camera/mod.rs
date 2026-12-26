use super::*;

const LEFT_HALF: CameraViewport = CameraViewport {
    x: 0.0,
    y: 0.0,
    width: 0.5,
    height: 1.0,
};

fn left_half_camera(_: &World, viewports: &mut HashMap<Entity, CameraViewport>) {
    viewports.insert(Entity::new(1, 1), LEFT_HALF);
}

#[test]
fn collected_viewports_are_the_registered_providers_and_nothing_older() {
    let mut world = World::new();
    let mut providers = CameraViewportProviders::new();
    providers.register_viewport_provider(left_half_camera);
    world.insert_resource(providers);

    let mut viewports = HashMap::from([(Entity::new(2, 1), CameraViewport::FULL)]);
    collect_camera_viewports(&world, &mut viewports);

    assert_eq!(viewports, HashMap::from([(Entity::new(1, 1), LEFT_HALF)]));
}

#[test]
fn without_providers_no_viewport_is_collected() {
    let world = World::new();
    let mut viewports = HashMap::from([(Entity::new(2, 1), CameraViewport::FULL)]);
    collect_camera_viewports(&world, &mut viewports);

    assert!(viewports.is_empty());
}

#[test]
fn pixel_rect_scales_normalized_origin_and_size_on_both_axes() {
    let viewport = CameraViewport {
        x: 0.25,
        y: 0.5,
        width: 0.5,
        height: 0.25,
    };
    assert_eq!(
        crate::engine::viewport_pixel_rect(viewport, 200, 100),
        CameraViewportPixels {
            x: 50,
            y: 50,
            width: 100,
            height: 25,
        }
    );
    assert_eq!(crate::engine::viewport_aspect(viewport, 200, 100), 4.0);
}

#[test]
fn cropped_to_output_is_identity_for_full_uv_and_matches_visible_window_for_overscan() {
    use crate::engine::{OutputUpscale, OutputUpscaleFilter};
    use glam::camera::rh::proj::directx::orthographic;
    use glam::{Vec3, Vec4};

    let render_vp = orthographic(-10.0625, 10.0625, -5.6875, 5.6875, -1000.0, 1000.0)
        * Mat4::from_translation(Vec3::new(-0.0625, 0.0, 0.0));
    let view = CurrentRenderView::new(None, RenderViewSpace::World2D, render_vp, Quat::IDENTITY, None);
    assert_eq!(view.cropped_to_output(OutputUpscale::FULL_LINEAR), view);

    let upscale = OutputUpscale {
        filter: OutputUpscaleFilter::Nearest,
        source_uv: [0.64 / 322.0, 1.0 / 182.0, 320.64 / 322.0, 181.0 / 182.0],
    };
    let visible_vp =
        orthographic(-10.0, 10.0, -5.625, 5.625, -1000.0, 1000.0) * Mat4::from_translation(Vec3::new(-0.04, 0.0, 0.0));
    let cropped = view.cropped_to_output(upscale);
    for point in [
        Vec4::new(9.5, 0.0, 0.0, 1.0),
        Vec4::new(-9.96, 5.625, 0.0, 1.0),
        Vec4::new(10.04, -5.625, 0.0, 1.0),
    ] {
        let got = cropped.view_projection * point;
        let want = visible_vp * point;
        assert!((got - want).abs().max_element() < 1e-5, "got {got:?}, want {want:?}");
    }
}
