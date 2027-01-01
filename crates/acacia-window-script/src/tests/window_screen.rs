use acacia_core::Rect;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_window::{
    PointerCapabilities, ScreenOrientation, ScreenOrientations, WindowCommand, WindowCommands, WindowDescriptor,
    WindowError, WindowSafeArea, WindowState, Windows,
};

use crate::Window;

fn harness(state: WindowState) -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(Windows::from_primary(state.clone()));
    harness.insert_resource(state);
    harness.insert_resource(WindowCommands::default());
    harness.insert_resource(PointerCapabilities {
        visibility: true,
        icons: true,
        locked: true,
        confined: true,
        click_through: true,
        custom_images: true,
    });
    let node = harness.spawn();
    (harness, node)
}

fn phone() -> WindowState {
    WindowState {
        width: 1080,
        height: 2400,
        safe_area: WindowSafeArea {
            top: 96.0,
            right: 0.0,
            bottom: 48.0,
            left: 12.0,
        },
        display_cutouts: vec![Rect::new(480.0, 0.0, 120.0, 96.0), Rect::new(0.0, 900.0, 40.0, 200.0)],
        reported_orientation: Some(ScreenOrientation::PortraitUpsideDown),
        allowed_orientations: ScreenOrientations::PORTRAIT | ScreenOrientations::PORTRAIT_UPSIDE_DOWN,
        ..WindowState::default()
    }
}

#[test]
fn a_window_reads_what_the_platform_reported_of_its_screen() {
    let (mut harness, node) = harness(phone());
    harness.ctx(node, |ctx| {
        let main = Window::main();

        assert_eq!(
            main.safe_area(ctx),
            Some(WindowSafeArea {
                top: 96.0,
                right: 0.0,
                bottom: 48.0,
                left: 12.0,
            })
        );
        assert_eq!(
            main.display_cutouts(ctx),
            Some(vec![
                Rect::new(480.0, 0.0, 120.0, 96.0),
                Rect::new(0.0, 900.0, 40.0, 200.0)
            ])
        );
        assert_eq!(main.orientation(ctx), Some(ScreenOrientation::PortraitUpsideDown));
        assert_eq!(
            main.allowed_orientations(ctx),
            Some(ScreenOrientations::PORTRAIT | ScreenOrientations::PORTRAIT_UPSIDE_DOWN)
        );
    });
}

#[test]
fn a_desktop_window_reads_defined_values_and_its_shape_as_its_orientation() {
    let wide = WindowState {
        width: 1280,
        height: 720,
        ..WindowState::default()
    };
    let (mut harness, node) = harness(wide);
    harness.ctx(node, |ctx| {
        let main = Window::main();

        assert_eq!(main.safe_area(ctx), Some(WindowSafeArea::NONE));
        assert_eq!(main.display_cutouts(ctx), Some(Vec::new()));
        assert_eq!(main.orientation(ctx), Some(ScreenOrientation::LandscapeLeft));
        assert_eq!(main.allowed_orientations(ctx), Some(ScreenOrientations::ALL));

        main.set_size(ctx, acacia_window::WindowSize::new(600, 800)).unwrap();
        assert_eq!(main.orientation(ctx), Some(ScreenOrientation::Portrait));
    });
}

#[test]
fn setting_allowed_orientations_queues_the_set_and_reads_what_is_applied() {
    let (mut harness, node) = harness(WindowState::default());
    harness.ctx(node, |ctx| {
        let main = Window::main();
        let landscape = ScreenOrientations::LANDSCAPE_LEFT | ScreenOrientations::LANDSCAPE_RIGHT;

        assert_eq!(main.set_allowed_orientations(ctx, landscape), Ok(()));

        assert_eq!(main.allowed_orientations(ctx), Some(ScreenOrientations::ALL));
        assert_eq!(
            ctx.resource::<WindowCommands>().unwrap().queue,
            vec![WindowCommand::SetAllowedOrientations {
                id: main.id(),
                allowed: landscape,
            }]
        );
    });
}

#[test]
fn an_empty_set_of_allowed_orientations_is_refused_and_queues_nothing() {
    let (mut harness, node) = harness(WindowState::default());
    harness.ctx(node, |ctx| {
        assert_eq!(
            Window::main().set_allowed_orientations(ctx, ScreenOrientations::NONE),
            Err(WindowError::EmptyOrientations)
        );
        assert!(ctx.resource::<WindowCommands>().unwrap().queue.is_empty());
    });
}

#[test]
fn a_closed_window_reads_nothing_of_its_screen_and_refuses_the_write() {
    let (mut harness, node) = harness(phone());
    harness.ctx(node, |ctx| {
        let map = Window::create(ctx, &WindowDescriptor::default()).unwrap();
        ctx.resource_mut::<Windows>().unwrap().remove(map.id());

        assert_eq!(map.safe_area(ctx), None);
        assert_eq!(map.display_cutouts(ctx), None);
        assert_eq!(map.orientation(ctx), None);
        assert_eq!(map.allowed_orientations(ctx), None);
        assert_eq!(
            map.set_allowed_orientations(ctx, ScreenOrientations::PORTRAIT),
            Err(WindowError::UnknownWindow(map.id()))
        );
    });
}
