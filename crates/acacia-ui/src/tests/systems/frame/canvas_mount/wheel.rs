// A mounted canvas is drawn inside the boxes holding its element, so a wheel
// none of its own boxes takes goes on to those boxes on its host, the way a
// component embedded in a Slint Flickable leaves it the wheel it cannot use.
// Which box keeps the wheel, and whether a box that refuses it lets it go on,
// is decided along that whole path as it is inside one canvas.

use super::input::{input_world, mount_controls, settle};
use super::*;
use acacia_window::{WindowInputFrames, WindowWheel, WindowWheelPhase, WindowWheelUnit};

/// A mounted document that is one box scrolling 300 pixels of content.
const SCROLL_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#scroll { width: 100%; height: 100%; overflow: auto; }
#tall { width: 100%; height: 300px; }
</style></head><body><div id="scroll"><div id="tall"></div></div></body></html>"#;

/// On the top 20 pixels of `#inner`, which the host's scroller shows above
/// where it cuts the rest away, clear of either scrollbar.
const ON_INNER: [f32; 2] = [650.0, 90.0];

/// Mount a canvas of [`SCROLL_DOC`] at `#inner` of `host`, with `style` added
/// to its box, and scroll that box to its end.
fn mount_scroll_at_its_end(
    world: &mut World,
    host: acacia_core::Entity,
    style: &str,
) -> acacia_core::Entity {
    let inner = element(world, host, "inner");
    let markup = SCROLL_DOC.replace("overflow: auto;", &format!("overflow: auto; {style}"));
    let child = world.spawn();
    world.add_component(child, overlay(loaded(&markup), OTHER_WINDOW));
    world.add_component(
        child,
        UICanvasMount {
            host,
            element: inner,
        },
    );
    settle(world);
    let scroll = node_index(world, child, "#scroll");
    let state = world
        .resource_mut::<UiDocumentStore>()
        .get_mut(child)
        .expect("the child is mounted");
    assert!(acacia_ui_mount::systems::scroll::scroll_to(state, scroll, [0.0, f32::MAX]).is_some());
    settle(world);
    assert_eq!(scrolled(world, child, "#scroll"), 240.0);
    child
}

/// [`input_world`] on a clock that starts at zero.
fn wheel_world() -> (World, acacia_core::Entity) {
    let (mut world, host) = input_world();
    world.insert_resource(acacia_app::Time::new());
    (world, host)
}

/// Route one frame `secs` after the last, with the pointer on [`ON_INNER`]
/// holding `buttons` and the frame's `wheels`.
fn frame(world: &mut World, secs: f32, buttons: &[&str], wheels: &[WindowWheel]) {
    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(secs);
    let frames = world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, ON_INNER, buttons);
    for &wheel in wheels {
        frames.drive_wheel(PRIMARY_WINDOW_ID, wheel);
    }
    route_frame(world);
}

/// A report that moves a box at once, `pixels` along y.
fn jump(pixels: f32) -> WindowWheel {
    WindowWheel {
        unit: WindowWheelUnit::Pixels,
        phase: WindowWheelPhase::Cancelled,
        delta: [0.0, pixels],
    }
}

/// How far down `selector` on `canvas` is scrolled.
fn scrolled(world: &World, canvas: acacia_core::Entity, selector: &str) -> f32 {
    offset_of(world, canvas, selector)[1]
}

/// The canvas and box of every scroll this frame published, with the pixels
/// each took.
fn scrolls(world: &World) -> Vec<(acacia_core::Entity, u32, [f32; 2])> {
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Scroll, UiEventPhase::Update))
        .map(|record| match record.event.payload.data() {
            Ok(UiActionPayloadData::Scroll(scroll)) => {
                (record.canvas, record.node, [scroll.delta_x, scroll.delta_y])
            }
            other => panic!("a scroll action must carry a scroll, got {other:?}"),
        })
        .collect()
}

#[test]
fn a_wheel_over_a_mounted_canvas_with_no_box_scrolls_the_box_holding_its_element() {
    let (mut world, host) = wheel_world();
    let inner = element(&world, host, "inner");
    mount_controls(&mut world, host, inner);
    let scroller = node_index(&world, host, "#scroller");

    frame(&mut world, 0.0, &[], &[jump(-20.0)]);
    assert_eq!(scrolled(&world, host, "#scroller"), 20.0);
    assert_eq!(
        scrolls(&world),
        vec![(host, scroller, [0.0, 20.0])],
        "the host publishes what its own box took"
    );
}

#[test]
fn a_wheel_a_mounted_box_at_its_end_cannot_use_goes_on_to_the_host() {
    let (mut world, host) = wheel_world();
    let child = mount_scroll_at_its_end(&mut world, host, "");

    frame(&mut world, 0.0, &[], &[jump(-20.0)]);
    assert_eq!(scrolled(&world, host, "#scroller"), 20.0);
    assert_eq!(scrolled(&world, child, "#scroll"), 240.0);
}

#[test]
fn the_host_box_the_wheel_moved_keeps_it_from_the_mounted_box_for_a_while() {
    let (mut world, host) = wheel_world();
    let child = mount_scroll_at_its_end(&mut world, host, "");

    frame(&mut world, 0.0, &[], &[jump(-20.0)]);
    assert_eq!(scrolled(&world, host, "#scroller"), 20.0);
    frame(&mut world, 0.1, &[], &[jump(20.0)]);
    assert_eq!(
        scrolled(&world, host, "#scroller"),
        0.0,
        "an outer box that just moved for the wheel keeps it from the box \
         inside, across the mount as inside one canvas"
    );
    assert_eq!(scrolled(&world, child, "#scroll"), 240.0);

    frame(&mut world, 1.0, &[], &[jump(20.0)]);
    assert_eq!(
        scrolled(&world, child, "#scroll"),
        220.0,
        "once the host has let it go, the innermost box is offered it first"
    );
    assert_eq!(scrolled(&world, host, "#scroller"), 0.0);
}

#[test]
fn a_mounted_box_that_contains_its_overscroll_keeps_the_wheel_from_the_host() {
    let (mut world, host) = wheel_world();
    let child = mount_scroll_at_its_end(&mut world, host, "overscroll-behavior-y: contain;");

    frame(&mut world, 0.0, &[], &[jump(-20.0)]);
    assert_eq!(scrolled(&world, host, "#scroller"), 0.0);
    assert_eq!(scrolled(&world, child, "#scroll"), 240.0);
}

#[test]
fn a_press_in_a_mounted_canvas_stops_the_host_box_its_wheel_set_gliding() {
    let (mut world, host) = wheel_world();
    mount_scroll_at_its_end(&mut world, host, "");
    let notch = WindowWheel {
        unit: WindowWheelUnit::Lines,
        phase: WindowWheelPhase::Moved,
        delta: [0.0, -1.0],
    };

    // The host's scroller has 40 pixels to go, which a line more than covers,
    // so it glides those 40; half the glide's time covers three quarters.
    frame(&mut world, 0.0, &[], &[notch]);
    frame(&mut world, 0.09, &["LeftButton"], &[]);
    let pressed = scrolled(&world, host, "#scroller");
    assert!(
        (pressed - 30.0).abs() < 0.05,
        "90 ms in, the box is at {pressed}"
    );
    frame(&mut world, 0.1, &[], &[]);
    frame(&mut world, 0.1, &[], &[]);
    assert_eq!(
        scrolled(&world, host, "#scroller"),
        pressed,
        "a press on what the box holds stops it where it has got to"
    );
}
