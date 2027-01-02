use super::*;
use acacia_core::engine::ToGlam;
use acacia_core::{Vector2, Vector2Int};
use acacia_editor_protocol::viewport::{GizmoIconComponent, GizmoKind};
use acacia_render2d::{PixelFramingMode, PixelScalingMode};

#[test]
fn a_2d_camera_is_marked_with_the_camera_icon() {
    crate::initialize_editor_registry();
    let icons = acacia_editor_protocol::editor_registry().entries::<GizmoIconComponent>();
    let cameras: Vec<&str> = icons
        .iter()
        .filter(|icon| icon.kind == GizmoKind::Camera)
        .map(|icon| icon.component)
        .collect();
    assert_eq!(cameras, ["acacia.render2d.Camera2D"]);
}

#[test]
fn camera_guides_include_virtual_reference_rect_when_framing_differs() {
    let mut app = acacia_app::App::new();
    app.world.register_component::<Camera2D>("Camera2D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app.world.insert_resource(PixelsPerUnit::new(16.0));
    let view = create(&mut app, acacia_core::Color::BLACK);
    let cam = app.world.spawn();
    app.world.add_component(
        cam,
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
            .with_framing_mode(PixelFramingMode::Expand)
            .with_reference_resolution(Vector2Int::new(320, 180))
            .expect("valid reference resolution")
            .with_zoom(1.0)
            .expect("valid zoom"),
    );
    app.world.add_component(
        cam,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(4.0, -2.0))
            .to_world(),
    );

    let guides = view.camera_guides(&app.world, [1280, 1080]);
    assert_eq!(
        guides.len(),
        2,
        "PixelPerfectViewport + Expand camera should emit outer viewport rect and virtual reference rect"
    );
    let expected_ref = Rect::from_center_size(Vector2::new(4.0, -2.0), Vector2::new(320.0 / 16.0, 180.0 / 16.0));
    assert_eq!(guides[1].0, cam);
    assert!((guides[1].1.min() - expected_ref.min()).length() < 1e-4);
    assert!((guides[1].1.max() - expected_ref.max()).length() < 1e-4);
}

#[test]
fn camera_2d_virtual_reference_rect_and_guides_cover_scaling_and_framing_modes() {
    let mut app = acacia_app::App::new();
    app.world.register_component::<Camera2D>("Camera2D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app.world.insert_resource(PixelsPerUnit::new(16.0));
    let view = create(&mut app, acacia_core::Color::BLACK);
    assert_eq!(view.pixels_per_unit(&app.world), Some(16.0));

    let screen = ScreenSize::new(1280, 1080);
    let settings = Render2DSettings::from_ppu(PixelsPerUnit::new(16.0));
    let free = Camera2D::default().with_scaling_mode(PixelScalingMode::Free);
    assert_eq!(
        camera_2d_virtual_reference_rect(&free, Vec2::ZERO, &screen, &settings),
        None
    );

    let direct = Camera2D::default()
        .with_scaling_mode(PixelScalingMode::PixelPerfectDirect)
        .with_framing_mode(PixelFramingMode::Crop)
        .with_reference_resolution(Vector2Int::new(320, 180))
        .expect("valid reference resolution")
        .with_zoom(2.0)
        .expect("valid zoom");
    let direct_ref = camera_2d_virtual_reference_rect(&direct, Vec2::new(1.0, 2.0), &screen, &settings)
        .expect("non-Free camera reports virtual reference rect");
    assert!((direct_ref.size().to_glam() - Vec2::new(320.0 / 32.0, 180.0 / 32.0)).length() < 1e-4);

    // Letterbox outer rect matches the virtual reference rect, so only one guide is emitted.
    let letterbox_cam = app.world.spawn();
    app.world.add_component(
        letterbox_cam,
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
            .with_framing_mode(PixelFramingMode::Letterbox)
            .with_reference_resolution(Vector2Int::new(320, 180))
            .expect("valid reference resolution"),
    );
    app.world
        .add_component(letterbox_cam, acacia_ecs::Transform2D::identity().to_world());
    assert_eq!(view.camera_guides(&app.world, [1280, 1080]).len(), 1);

    // Switching to Crop makes outer rect differ from reference rect -> 2 guides.
    app.world.add_component(letterbox_cam, direct);
    assert_eq!(view.camera_guides(&app.world, [1280, 1080]).len(), 2);

    // Free camera emits only the single viewport rect.
    app.world.add_component(letterbox_cam, free);
    assert_eq!(view.camera_guides(&app.world, [1280, 1080]).len(), 1);
}
