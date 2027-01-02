// How the wheel moves a box, on a clock the test drives: a notch glides the
// way Slint's Flickable glides it, a trackpad is followed and then flung, the
// box that keeps the wheel is decided the way Slint decides it, and a frame is
// asked for only while something is still moving.

use super::*;
use acacia_ui_api::motion::{UIMotionHost, UIMotionPort, UIScrollMotion};
use acacia_window::{WindowInputFrames, WindowWheel, WindowWheelPhase, WindowWheelUnit};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
struct TestScrollTracks(Mutex<HashMap<(acacia_core::Entity, Entity), UIScrollMotion>>);

impl acacia_ecs::Resource for TestScrollTracks {}

struct TestScrollMotionHost;

impl UIMotionHost for TestScrollMotionHost {
    fn collect_canvas_transition_elements(&self, _world: &World, _canvas: acacia_core::Entity, out: &mut Vec<Entity>) {
        out.clear();
    }
    fn reconcile_element_transitions(
        &self,
        _world: &mut World,
        _canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        _element: Entity,
        _reduced_motion: bool,
        _candidates: &[acacia_ui_api::motion::UITransitionCandidate],
    ) {
    }
    fn reconcile_element_animations(
        &self,
        _world: &mut World,
        _canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        _element: Entity,
        _reduced_motion: bool,
        _inputs: &[acacia_ui_api::motion::UIKeyframeTrackInput],
    ) {
    }
    fn flush_restyled_elements(
        &self,
        _world: &mut World,
        _canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        _elements: &[Entity],
    ) {
    }
    fn sync_canvas_clock(&self, _world: &mut World, _canvas: acacia_core::Entity, _clock: acacia_core::ClockId) {}
    fn clear_canvas(&self, _world: &mut World, _canvas: acacia_core::Entity) {}
    fn prune_element(&self, _world: &mut World, _canvas: acacia_core::Entity, _element: Entity) {}
    fn has_moving_tracks(&self, _world: &World, _canvas: acacia_core::Entity) -> bool {
        false
    }
    fn start_scroll_motion(
        &self,
        world: &World,
        canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        node: Entity,
        motion: UIScrollMotion,
    ) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>() {
            tracks.0.lock().unwrap().insert((canvas, node), motion);
        }
    }
    fn stop_scroll_motion(&self, world: &World, canvas: acacia_core::Entity, node: Entity) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>() {
            tracks.0.lock().unwrap().remove(&(canvas, node));
        }
    }
    fn scroll_motion(&self, world: &World, canvas: acacia_core::Entity, node: Entity) -> Option<UIScrollMotion> {
        world
            .resources()
            .borrow::<TestScrollTracks>()?
            .0
            .lock()
            .unwrap()
            .get(&(canvas, node))
            .copied()
    }
    fn set_scroll_motion_wrote(&self, world: &World, canvas: acacia_core::Entity, node: Entity, wrote: [f32; 2]) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>()
            && let Some(motion) = tracks.0.lock().unwrap().get_mut(&(canvas, node))
        {
            motion.wrote = wrote;
        }
    }
    fn disable_scroll_motion_merge(&self, world: &World, canvas: acacia_core::Entity, node: Entity) {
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
        out: &mut Vec<(Entity, UIScrollMotion)>,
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

pub(super) fn install_test_scroll_motion_host(world: &mut World) {
    world.insert_resource(TestScrollTracks::default());
    world.insert_resource(UIMotionPort::new(&TEST_SCROLL_HOST));
}

/// 1000 pixels of content under the 100x50 viewport of `scroll_canvas`.
const TALL: &str = r#"<div id="content" style="top: 0; width: 100px; height: 1000px;"></div>"#;

/// Put `world` on a clock that starts at zero, under a host that runs a frame
/// only when asked to.
fn clocked(world: &mut World) -> acacia_app::FrameDemand {
    install_test_scroll_motion_host(world);
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    world.insert_resource(demand.clone());
    demand
}

/// Run one frame `secs` after the last, with the pointer at `position`
/// holding `buttons` and the frame's `wheels`, and say whether the frame asked
/// for another.
fn frame(
    world: &mut World,
    demand: &acacia_app::FrameDemand,
    secs: f32,
    position: [f32; 2],
    buttons: &[&str],
    wheels: &[WindowWheel],
) -> bool {
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(secs);
    let _ = demand.take_work();
    let mut frames = world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, buttons);
    for &wheel in wheels {
        frames.drive_wheel(PRIMARY_WINDOW_ID, wheel);
    }
    route_frame(world);
    ui_motion_frame_system(world);
    demand.has_update_work()
}

/// Run one frame `secs` after the last in which the platform reported
/// nothing, and say whether it asked for another.
fn tick(world: &mut World, demand: &acacia_app::FrameDemand, secs: f32) -> bool {
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(secs);
    let _ = demand.take_work();
    world.resource_mut::<WindowInputFrames>().begin_frame();
    route_frame(world);
    ui_motion_frame_system(world);
    demand.has_update_work()
}

/// One notch of a wheel that clicks, `lines` of them along y.
fn notch(lines: [f32; 2]) -> WindowWheel {
    WindowWheel {
        unit: WindowWheelUnit::Lines,
        phase: WindowWheelPhase::Moved,
        delta: lines,
    }
}

/// One trackpad report of `pixels` in `phase`.
fn finger(phase: WindowWheelPhase, pixels: [f32; 2]) -> WindowWheel {
    WindowWheel {
        unit: WindowWheelUnit::Pixels,
        phase,
        delta: pixels,
    }
}

/// A report that moves a box at once, `pixels` along y.
fn jump(pixels: f32) -> WindowWheel {
    finger(WindowWheelPhase::Cancelled, [0.0, pixels])
}

fn near(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 0.05
}

#[test]
fn a_notch_glides_its_line_over_180_ms_slowing_evenly_to_rest() {
    let (mut world, entity) = scroll_canvas("", TALL);
    let demand = clocked(&mut world);
    let viewport = node_index(&world, entity, "#viewport");
    let at = [20.0, 20.0];

    let asks = frame(&mut world, &demand, 0.125, at, &[], &[notch([0.0, -1.0])]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a glide moves the box from the next frame on"
    );
    assert!(asks, "a gliding box asks for the frame that moves it");

    // Half the glide's time covers three quarters of its 60-pixel line:
    // Slint's constant deceleration, which comes to rest on the line.
    assert!(tick(&mut world, &demand, 0.09));
    let halfway = offset_of(&world, entity, "#viewport")[1];
    assert!(near(halfway, 45.0), "90 ms in, the box is at {halfway}");
    assert_eq!(frame_scrolls(&world), vec![(viewport, [0.0, halfway])]);

    let asks = tick(&mut world, &demand, 0.1);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 60.0]);
    assert!(!asks, "a box at rest asks for nothing");
    assert!(!tick(&mut world, &demand, 0.1));
    assert_eq!(frame_scrolls(&world), vec![]);
}

#[test]
fn a_notch_that_arrives_mid_glide_adds_what_the_glide_had_left() {
    let (mut world, entity) = scroll_canvas("", TALL);
    let demand = clocked(&mut world);
    let at = [20.0, 20.0];

    frame(&mut world, &demand, 0.125, at, &[], &[notch([0.0, -1.0])]);
    // Halfway through, the first glide has 15 of its 60 pixels left, so the
    // second notch glides 75 pixels from where the box has got to.
    frame(&mut world, &demand, 0.09, at, &[], &[notch([0.0, -1.0])]);
    let from = offset_of(&world, entity, "#viewport")[1];
    assert!(near(from, 45.0), "the first glide had reached {from}");

    assert!(tick(&mut world, &demand, 0.09));
    let halfway = offset_of(&world, entity, "#viewport")[1];
    assert!(near(halfway, 45.0 + 75.0 * 0.75), "the second glide is at {halfway}");
    assert!(!tick(&mut world, &demand, 0.1));
    let end = offset_of(&world, entity, "#viewport")[1];
    assert!(near(end, 120.0), "two notches end two lines down, at {end}");
}

#[test]
fn a_trackpad_is_followed_while_it_moves_and_flung_when_the_fingers_lift() {
    let (mut world, entity) = scroll_canvas("", TALL);
    let demand = clocked(&mut world);
    let viewport = node_index(&world, entity, "#viewport");
    let at = [20.0, 20.0];
    let step = 1.0 / 64.0;

    frame(
        &mut world,
        &demand,
        0.125,
        at,
        &[],
        &[finger(WindowWheelPhase::Started, [0.0, 0.0])],
    );
    for moves in 1..=3 {
        let asks = frame(
            &mut world,
            &demand,
            step,
            at,
            &[],
            &[finger(WindowWheelPhase::Moved, [0.0, -10.0])],
        );
        assert_eq!(
            offset_of(&world, entity, "#viewport"),
            [0.0, 10.0 * moves as f32],
            "each movement moves the box at once"
        );
        assert_eq!(frame_scrolls(&world), vec![(viewport, [0.0, 10.0])]);
        assert!(!asks, "a box that follows the fingers asks for no frame");
    }

    // The fingers last moved 20 pixels in 1/32 s, 640 pixels a second, which
    // 2000 pixels a second squared brings to rest 0.32 s and 102.4 pixels on.
    let asks = frame(
        &mut world,
        &demand,
        step,
        at,
        &[],
        &[finger(WindowWheelPhase::Ended, [0.0, 0.0])],
    );
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 30.0]);
    assert!(asks, "a flung box asks for the frame that moves it");
    assert!(tick(&mut world, &demand, 0.16));
    let halfway = offset_of(&world, entity, "#viewport")[1];
    assert!(near(halfway, 30.0 + 76.8), "halfway through the fling: {halfway}");
    assert!(!tick(&mut world, &demand, 0.2));
    let end = offset_of(&world, entity, "#viewport")[1];
    assert!(near(end, 30.0 + 102.4), "the fling comes to rest at {end}");
}

#[test]
fn a_gesture_that_opens_with_a_movement_moves_at_once_and_is_followed() {
    let (mut world, entity) = scroll_canvas("", TALL);
    let demand = clocked(&mut world);
    let at = [20.0, 20.0];

    // The Slint editor hands such an opening on as a jump; the box that
    // takes it also holds the gesture, so what follows is followed.
    let asks = frame(
        &mut world,
        &demand,
        0.125,
        at,
        &[],
        &[finger(WindowWheelPhase::Started, [0.0, -30.0])],
    );
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 30.0]);
    assert!(!asks);
    let asks = frame(
        &mut world,
        &demand,
        1.0 / 64.0,
        at,
        &[],
        &[finger(WindowWheelPhase::Moved, [0.0, -10.0])],
    );
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 40.0]);
    assert!(!asks, "a held gesture is followed rather than glided");
}

/// An outer box holding an inner one with 30 pixels of its own to scroll,
/// under the pointer at the top.
const NESTED: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; left: 0; }
#outer { top: 0; width: 100px; height: 100px; overflow-x: hidden; overflow-y: scroll; }
#inner { top: 0; width: 100px; height: 50px; overflow-x: hidden; overflow-y: scroll; }
#short { top: 0; width: 100px; height: 80px; }
#tall { top: 60px; width: 100px; height: 300px; }
</style></head><body>
  <div id="outer"><div id="inner"><div id="short"></div></div><div id="tall"></div></div>
</body></html>"#;

#[test]
fn a_box_at_its_end_keeps_the_wheel_for_400_ms_after_it_last_moved() {
    let (mut world, entity) = input_canvas(NESTED, 200, 200);
    let demand = clocked(&mut world);
    let at = [20.0, 10.0];

    frame(&mut world, &demand, 0.125, at, &[], &[jump(-100.0)]);
    assert_eq!(offset_of(&world, entity, "#inner"), [0.0, 30.0]);

    // At its end the box moves no further, and keeps the wheel from the box
    // holding it however often the wheel turns inside those 400 ms.
    for _ in 0..3 {
        frame(&mut world, &demand, 0.13, at, &[], &[jump(-20.0)]);
        assert_eq!(offset_of(&world, entity, "#outer"), [0.0, 0.0]);
    }
    // Turning the wheel at its end did not stretch the hold, as it does in
    // Slint: 410 ms after the box last moved, the wheel carries on outwards.
    frame(&mut world, &demand, 0.02, at, &[], &[jump(-20.0)]);
    assert_eq!(offset_of(&world, entity, "#inner"), [0.0, 30.0]);
    assert_eq!(offset_of(&world, entity, "#outer"), [0.0, 20.0]);
}

/// An outer box with an inner one lower down its content, which the outer box
/// scrolling 60 pixels brings under a pointer at y 60.
const OUTER_FIRST: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; left: 0; }
#outer { top: 0; width: 100px; height: 100px; overflow-x: hidden; overflow-y: scroll; }
#inner { top: 100px; width: 100px; height: 50px; overflow: scroll; }
#rows { top: 0; width: 300px; height: 300px; }
#tail { top: 150px; width: 100px; height: 400px; }
</style></head><body>
  <div id="outer"><div id="inner"><div id="rows"></div></div><div id="tail"></div></div>
</body></html>"#;

#[test]
fn a_box_that_moved_keeps_the_wheel_from_the_boxes_inside_it_for_800_ms() {
    let (mut world, entity) = input_canvas(OUTER_FIRST, 200, 200);
    let demand = clocked(&mut world);
    let at = [20.0, 60.0];

    frame(&mut world, &demand, 0.125, at, &[], &[jump(-60.0)]);
    assert_eq!(offset_of(&world, entity, "#outer"), [0.0, 60.0]);

    // The inner box is under the pointer now, and the outer one still takes
    // the wheel 790 ms after it moved.
    frame(&mut world, &demand, 0.79, at, &[], &[jump(-10.0)]);
    assert_eq!(offset_of(&world, entity, "#outer"), [0.0, 70.0]);
    assert_eq!(offset_of(&world, entity, "#inner"), [0.0, 0.0]);

    // 810 ms after it last moved, the box under the pointer has it.
    frame(&mut world, &demand, 0.81, at, &[], &[jump(-10.0)]);
    assert_eq!(offset_of(&world, entity, "#outer"), [0.0, 70.0]);
    assert_eq!(offset_of(&world, entity, "#inner"), [0.0, 10.0]);
}

#[test]
fn a_pointer_that_strays_two_pixels_frees_the_wheel_for_the_box_under_it() {
    let (mut world, entity) = input_canvas(OUTER_FIRST, 200, 200);
    let demand = clocked(&mut world);

    frame(&mut world, &demand, 0.125, [20.0, 60.0], &[], &[jump(-60.0)]);
    // A pixel's stray keeps the wheel with the box that moved for it.
    frame(&mut world, &demand, 0.1, [21.0, 60.0], &[], &[jump(-10.0)]);
    assert_eq!(offset_of(&world, entity, "#outer"), [0.0, 70.0]);
    // Two pixels from where it last moved, the pointer has left it.
    frame(&mut world, &demand, 0.1, [23.0, 60.0], &[], &[jump(-10.0)]);
    assert_eq!(offset_of(&world, entity, "#outer"), [0.0, 70.0]);
    assert_eq!(offset_of(&world, entity, "#inner"), [0.0, 10.0]);
}

#[test]
fn a_report_along_an_axis_a_box_cannot_scroll_leaves_it_at_once() {
    let (mut world, entity) = input_canvas(OUTER_FIRST, 200, 200);
    let demand = clocked(&mut world);
    let at = [20.0, 60.0];

    frame(&mut world, &demand, 0.125, at, &[], &[jump(-60.0)]);
    // The outer box only scrolls down, so a report across, however soon,
    // goes to the box under the pointer that scrolls across.
    frame(
        &mut world,
        &demand,
        0.1,
        at,
        &[],
        &[finger(WindowWheelPhase::Cancelled, [-20.0, 0.0])],
    );
    assert_eq!(offset_of(&world, entity, "#outer"), [0.0, 60.0]);
    assert_eq!(offset_of(&world, entity, "#inner"), [20.0, 0.0]);
}

#[test]
fn a_wheel_over_a_bar_moves_its_box_along_the_bar_at_once() {
    let square = r#"<div id="content" style="top: 0; width: 300px; height: 300px;"></div>"#;
    let (mut world, entity) = scroll_canvas("", square);
    let demand = clocked(&mut world);
    // The vertical bar runs down x 88..100.
    let on_bar = [94.0, 12.0];

    // The bar takes the part of a notch along it, at once, and none across.
    let asks = frame(&mut world, &demand, 0.125, on_bar, &[], &[notch([-1.0, -1.0])]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 60.0]);
    assert!(!asks, "a jump asks for no frame");

    // A notch with nothing along the bar falls to the box, which glides it.
    let asks = frame(&mut world, &demand, 0.125, on_bar, &[], &[notch([-1.0, 0.0])]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 60.0]);
    assert!(asks);
    tick(&mut world, &demand, 0.2);
    assert_eq!(offset_of(&world, entity, "#viewport"), [60.0, 60.0]);

    // Shift turns the wheel for the box, not for the bar, which reads the
    // wheel as the platform reported it.
    acacia_app::engine::TimeState::of_mut(&mut world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(0.125);
    let mut frames = world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, on_bar, &[]);
    frames.drive_wheel(PRIMARY_WINDOW_ID, notch([0.0, -1.0]));
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["ShiftLeft"]);
    route_frame(&mut world);
    assert_eq!(offset_of(&world, entity, "#viewport"), [60.0, 120.0]);
}

/// A list of 40-pixel rows in a 100-pixel box.
const ROWS: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#list { width: 200px; height: 100px; overflow-y: scroll; }
.row { height: 40px; }
</style></head><body><div id="list">
<div id="a" class="row"></div><div id="b" class="row"></div><div id="c" class="row"></div>
<div id="d" class="row"></div><div id="e" class="row"></div><div id="f" class="row"></div>
</div></body></html>"#;

#[test]
fn hover_follows_the_content_in_every_frame_the_wheel_moves_it() {
    let (mut world, entity) = input_canvas(ROWS, 200, 200);
    let demand = clocked(&mut world);
    let [b, c, d] = ["#b", "#c", "#d"].map(|selector| node_index(&world, entity, selector));
    let at = [20.0, 20.0];

    frame(&mut world, &demand, 0.125, at, &[], &[notch([0.0, -1.0])]);
    // 45 pixels in, the pointer at y 20 is over y 65 of the list: row b.
    tick(&mut world, &demand, 0.09);
    assert_eq!(canvas(&world, entity).hovered_node, Some(b));
    // At rest 60 pixels in, it is over y 80: row c.
    tick(&mut world, &demand, 0.1);
    assert_eq!(canvas(&world, entity).hovered_node, Some(c));
    // A jump of 40 more puts row d under it in the frame it jumps.
    let asks = frame(&mut world, &demand, 0.125, at, &[], &[jump(-40.0)]);
    assert_eq!(canvas(&world, entity).hovered_node, Some(d));
    assert!(!asks, "hover caught up in that frame, so it asks for none after");
}

#[test]
fn a_press_stops_a_glide_where_it_has_got_to() {
    let (mut world, entity) = scroll_canvas("", TALL);
    let demand = clocked(&mut world);
    let at = [20.0, 20.0];

    frame(&mut world, &demand, 0.125, at, &[], &[notch([0.0, -1.0])]);
    frame(&mut world, &demand, 0.09, at, &["LeftButton"], &[]);
    let stopped = offset_of(&world, entity, "#viewport")[1];
    assert!(near(stopped, 45.0), "the glide had reached {stopped}");
    assert!(!tick(&mut world, &demand, 0.1));
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, stopped]);
}
