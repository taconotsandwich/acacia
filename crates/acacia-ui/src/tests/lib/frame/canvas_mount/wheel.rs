use acacia_ui_mount::UIActionQueueExt;
// A mounted canvas is drawn inside the boxes holding its element, so a wheel
// none of its own boxes takes goes on to those boxes on its host, the way a
// component embedded in a Slint Flickable leaves it the wheel it cannot use.
// Which box keeps the wheel, and whether a box that refuses it lets it go on,
// is decided along that whole path as it is inside one canvas.

use super::input::{input_world, mount_controls, settle};
use super::*;
use acacia_window::{WindowInputFrames, WindowWheel, WindowWheelPhase, WindowWheelUnit};

/// A mounted document that is one box scrolling 300 pixels of content.
const SCROLL_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#scroll { width: 100%; height: 100%; overflow: auto; }
#tall { width: 100%; height: 300px; }
</style></head><body><div id="scroll"><div id="tall"></div></div></body></html>"#;

/// On the top 20 pixels of `#inner`, which the host's scroller shows above
/// where it cuts the rest away, clear of either scrollbar.
const ON_INNER: [f32; 2] = [650.0, 90.0];

/// Mount a canvas of [`SCROLL_DOC`] at `#inner` of `host`, with `style` added
/// to its box, and scroll that box to its end.
fn mount_scroll_at_its_end(world: &mut World, host: acacia_core::Entity, style: &str) -> acacia_core::Entity {
    let inner = element(world, host, "inner");
    let markup = SCROLL_DOC.replace("overflow: auto;", &format!("overflow: auto; {style}"));
    let child = world.spawn();
    world.add_component(child, overlay(loaded(&markup), OTHER_WINDOW));
    world.add_component(child, UICanvasMount::new(host, inner));
    settle(world);
    let scroll = node_index(world, child, "#scroll");
    with_canvas_mut(world, child, |world, state| {
        assert!(acacia_ui_mount::systems::scroll::scroll_to(world, state, scroll, [0.0, f32::MAX]).is_some());
    });
    settle(world);
    assert_eq!(scrolled(world, child, "#scroll"), 240.0);
    child
}

#[derive(Default)]
struct TestScrollTracks(
    std::sync::Mutex<
        std::collections::HashMap<(acacia_core::Entity, acacia_core::Entity), acacia_ui_api::motion::UIScrollMotion>,
    >,
);

impl acacia_ecs::Resource for TestScrollTracks {}

struct TestScrollMotionHost;

impl acacia_ui_api::motion::UIMotionHost for TestScrollMotionHost {
    fn collect_canvas_transition_elements(
        &self,
        _world: &World,
        _canvas: acacia_core::Entity,
        out: &mut Vec<acacia_core::Entity>,
    ) {
        out.clear();
    }
    fn reconcile_element_transitions(
        &self,
        _world: &mut World,
        _canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        _element: acacia_core::Entity,
        _reduced_motion: bool,
        _candidates: &[acacia_ui_api::motion::UITransitionCandidate],
    ) {
    }
    fn reconcile_element_animations(
        &self,
        _world: &mut World,
        _canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        _element: acacia_core::Entity,
        _reduced_motion: bool,
        _inputs: &[acacia_ui_api::motion::UIKeyframeTrackInput],
    ) {
    }
    fn flush_restyled_elements(
        &self,
        _world: &mut World,
        _canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        _elements: &[acacia_core::Entity],
    ) {
    }
    fn sync_canvas_clock(&self, _world: &mut World, _canvas: acacia_core::Entity, _clock: acacia_core::ClockId) {}
    fn clear_canvas(&self, _world: &mut World, _canvas: acacia_core::Entity) {}
    fn prune_element(&self, _world: &mut World, _canvas: acacia_core::Entity, _element: acacia_core::Entity) {}
    fn has_moving_tracks(&self, _world: &World, _canvas: acacia_core::Entity) -> bool {
        false
    }
    fn start_scroll_motion(
        &self,
        world: &World,
        canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        node: acacia_core::Entity,
        motion: acacia_ui_api::motion::UIScrollMotion,
    ) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>() {
            tracks.0.lock().unwrap().insert((canvas, node), motion);
        }
    }
    fn stop_scroll_motion(&self, world: &World, canvas: acacia_core::Entity, node: acacia_core::Entity) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>() {
            tracks.0.lock().unwrap().remove(&(canvas, node));
        }
    }
    fn scroll_motion(
        &self,
        world: &World,
        canvas: acacia_core::Entity,
        node: acacia_core::Entity,
    ) -> Option<acacia_ui_api::motion::UIScrollMotion> {
        world
            .resources()
            .borrow::<TestScrollTracks>()?
            .0
            .lock()
            .unwrap()
            .get(&(canvas, node))
            .copied()
    }
    fn set_scroll_motion_wrote(
        &self,
        world: &World,
        canvas: acacia_core::Entity,
        node: acacia_core::Entity,
        wrote: [f32; 2],
    ) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>()
            && let Some(motion) = tracks.0.lock().unwrap().get_mut(&(canvas, node))
        {
            motion.wrote = wrote;
        }
    }
    fn disable_scroll_motion_merge(&self, world: &World, canvas: acacia_core::Entity, node: acacia_core::Entity) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>()
            && let Some(motion) = tracks.0.lock().unwrap().get_mut(&(canvas, node))
        {
            motion.merges = false;
        }
    }
    fn collect_scroll_motions(
        &self,
        world: &World,
        canvas: acacia_core::Entity,
        only_smooth: bool,
        out: &mut Vec<(acacia_core::Entity, acacia_ui_api::motion::UIScrollMotion)>,
    ) {
        out.clear();
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>() {
            for (&(c, node), &motion) in tracks.0.lock().unwrap().iter() {
                if c == canvas && (!only_smooth || motion.smooth) {
                    out.push((node, motion));
                }
            }
            out.sort_unstable_by_key(|&(node, _)| node);
        }
    }
    fn has_moving_scroll_tracks(&self, world: &World, canvas: acacia_core::Entity, now: f64) -> bool {
        world.resources().borrow::<TestScrollTracks>().is_some_and(|tracks| {
            tracks
                .0
                .lock()
                .unwrap()
                .iter()
                .any(|(&(c, _), motion)| c == canvas && now < motion.end())
        })
    }
}

static TEST_SCROLL_HOST: TestScrollMotionHost = TestScrollMotionHost;

/// [`input_world`] on a clock that starts at zero.
fn wheel_world() -> (World, acacia_core::Entity) {
    let (mut world, host) = input_world();
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    world.insert_resource(TestScrollTracks::default());
    world.insert_resource(acacia_ui_api::motion::UIMotionPort::new(&TEST_SCROLL_HOST));
    (world, host)
}

/// Route one frame `secs` after the last, with the pointer on [`ON_INNER`]
/// holding `buttons` and the frame's `wheels`.
fn frame(world: &mut World, secs: f32, buttons: &[&str], wheels: &[WindowWheel]) {
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(secs);
    let mut frames = world.resource_mut::<WindowInputFrames>();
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
fn scrolls(world: &World) -> Vec<(acacia_core::Entity, acacia_core::Entity, [f32; 2])> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Scroll, UIEventPhase::Update))
        .map(|record| match record.event.payload.data() {
            UIActionPayloadData::Scroll(scroll) => (record.canvas, record.node, [scroll.delta_x, scroll.delta_y]),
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
    assert!((pressed - 30.0).abs() < 0.05, "90 ms in, the box is at {pressed}");
    frame(&mut world, 0.1, &[], &[]);
    frame(&mut world, 0.1, &[], &[]);
    assert_eq!(
        scrolled(&world, host, "#scroller"),
        pressed,
        "a press on what the box holds stops it where it has got to"
    );
}
