//! How a box's scrolling comes to rest, on a clock the test drives: a finger
//! lifted while it drags flings the box on the trackpad's fling, a finger that
//! held still first leaves it where it is, and every box that moved says once
//! that it came to rest, when nothing moves or holds it any more.

use super::*;
use acacia_window::{WindowInputFrames, WindowWheel, WindowWheelPhase, WindowWheelUnit};

/// 1000 pixels of content under the 100x50 viewport of `scroll_canvas`.
const TALL: &str = r#"<div id="content" style="top: 0; width: 100px; height: 1000px;"></div>"#;

/// One frame at sixty frames a second.
const FRAME: f32 = 1.0 / 60.0;

/// Mount the tall page on a clock at zero, under a host that runs a frame only
/// when asked to, and answer the viewport.
fn tall() -> (World, acacia_core::Entity, acacia_app::FrameDemand, u32) {
    let (mut world, entity) = scroll_canvas("", TALL);
    world.insert_resource(acacia_app::Time::new());
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    world.insert_resource(demand.clone());
    let viewport = node_index(&world, entity, "#viewport");
    (world, entity, demand, viewport)
}

/// Move the clock `secs` on and forget what the last frame asked for.
fn advance(world: &mut World, demand: &acacia_app::FrameDemand, secs: f32) {
    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(secs);
    let _ = demand.take_work();
}

/// Run the frame's input and motion passes, and say whether it asked for
/// another.
fn finish(world: &mut World, demand: &acacia_app::FrameDemand) -> bool {
    route_frame(world);
    ui_motion_frame_system(world);
    demand.has_update_work()
}

/// Run a frame `secs` after the last with the finger at `at`, still on the
/// glass while `touching`.
fn touch(
    world: &mut World,
    demand: &acacia_app::FrameDemand,
    secs: f32,
    at: [f32; 2],
    touching: bool,
) -> bool {
    advance(world, demand, secs);
    drive_contacts(world, &[(1, at, touching)]);
    finish(world, demand)
}

/// Run a frame `secs` after the last with the pointer over the viewport and
/// the frame's `wheels`.
fn wheel(
    world: &mut World,
    demand: &acacia_app::FrameDemand,
    secs: f32,
    wheels: &[WindowWheel],
) -> bool {
    advance(world, demand, secs);
    let frames = world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, [20.0, 20.0], &[]);
    for &turn in wheels {
        frames.drive_wheel(PRIMARY_WINDOW_ID, turn);
    }
    finish(world, demand)
}

/// Run a frame `secs` after the last in which the platform reported nothing.
fn tick(world: &mut World, demand: &acacia_app::FrameDemand, secs: f32) -> bool {
    advance(world, demand, secs);
    world.resource_mut::<WindowInputFrames>().begin_frame();
    finish(world, demand)
}

/// A trackpad report of `pixels` in `phase`.
fn finger(phase: WindowWheelPhase, pixels: [f32; 2]) -> WindowWheel {
    WindowWheel {
        unit: WindowWheelUnit::Pixels,
        phase,
        delta: pixels,
    }
}

/// One notch of a wheel that clicks, a line down.
fn notch() -> WindowWheel {
    WindowWheel {
        unit: WindowWheelUnit::Lines,
        phase: WindowWheelPhase::Moved,
        delta: [0.0, -1.0],
    }
}

/// The boxes this frame said came to rest.
fn rests(world: &World) -> Vec<u32> {
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Scroll, UiEventPhase::End))
        .map(|record| record.node)
        .collect()
}

fn near(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 0.05
}

/// Land a finger on the viewport and drag the content thirty pixels up, ten a
/// frame, the way a pan that is still moving does.
fn drag_up(world: &mut World, demand: &acacia_app::FrameDemand) {
    touch(world, demand, FRAME, [20.0, 48.0], true);
    // Ten pixels is past the slop: the pan opens, and moves nothing yet.
    touch(world, demand, FRAME, [20.0, 38.0], true);
    for y in [28.0, 18.0, 8.0] {
        touch(world, demand, FRAME, [20.0, y], true);
        assert_eq!(
            rests(world),
            Vec::<u32>::new(),
            "a dragging finger holds the box"
        );
    }
}

#[test]
fn a_finger_lifted_while_it_drags_flings_the_box_on_the_trackpads_curve() {
    let (mut world, entity, demand, viewport) = tall();
    drag_up(&mut world, &demand);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 30.0]);

    let asks = touch(&mut world, &demand, FRAME, [20.0, 8.0], false);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 30.0],
        "a fling moves the box from the next frame on"
    );
    assert!(asks, "a flung box asks for the frame that moves it");
    assert_eq!(rests(&world), Vec::<u32>::new());

    // Ten pixels a frame is 600 pixels a second, which the trackpad's
    // deceleration of 2000 px/s² brings to rest 90 pixels on, after 0.3 s:
    // 50 of them in the first tenth of a second and 80 by the second.
    assert!(tick(&mut world, &demand, 0.1));
    let early = offset_of(&world, entity, "#viewport")[1];
    assert!(
        near(early, 80.0),
        "0.1 s after the lift the box is at {early}"
    );
    assert_eq!(frame_scrolls(&world), vec![(viewport, [0.0, early - 30.0])]);
    assert_eq!(
        rests(&world),
        Vec::<u32>::new(),
        "a flung box has not come to rest"
    );
    assert!(tick(&mut world, &demand, 0.1));
    let later = offset_of(&world, entity, "#viewport")[1];
    assert!(
        near(later, 110.0),
        "0.2 s after the lift the box is at {later}"
    );

    let asks = tick(&mut world, &demand, 0.15);
    let end = offset_of(&world, entity, "#viewport")[1];
    assert!(near(end, 120.0), "the fling ends at {end}");
    assert_eq!(
        rests(&world),
        [viewport],
        "the frame the fling ends on says the box came to rest"
    );
    assert!(!asks, "a box at rest asks for nothing");

    assert!(!tick(&mut world, &demand, 0.1));
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, end]);
    assert_eq!(
        rests(&world),
        Vec::<u32>::new(),
        "a box says it came to rest once"
    );
}

#[test]
fn a_finger_held_still_before_it_lifts_leaves_the_box_where_it_is() {
    let (mut world, entity, demand, viewport) = tall();
    drag_up(&mut world, &demand);

    touch(&mut world, &demand, 0.15, [20.0, 8.0], true);
    assert_eq!(
        rests(&world),
        Vec::<u32>::new(),
        "a finger resting on the box it dragged still holds it"
    );

    touch(&mut world, &demand, FRAME, [20.0, 8.0], false);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 30.0],
        "a pan that held still past the fling window does not fling"
    );
    assert_eq!(
        rests(&world),
        [viewport],
        "letting go of a box nothing else moves lets it rest at once"
    );

    assert!(!tick(&mut world, &demand, 0.1));
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 30.0]);
    assert_eq!(rests(&world), Vec::<u32>::new());
}

#[test]
fn a_glide_comes_to_rest_once_however_many_notches_it_took() {
    let (mut world, entity, demand, viewport) = tall();
    let mut heard = Vec::new();

    wheel(&mut world, &demand, 0.125, &[notch()]);
    heard.extend(rests(&world));
    tick(&mut world, &demand, 0.09);
    heard.extend(rests(&world));
    // A notch mid-glide adds what the glide had left rather than resting.
    wheel(&mut world, &demand, 0.05, &[notch()]);
    heard.extend(rests(&world));
    assert_eq!(
        heard,
        Vec::<u32>::new(),
        "a gliding box has not come to rest"
    );

    for _ in 0..3 {
        tick(&mut world, &demand, 0.1);
        heard.extend(rests(&world));
    }
    let end = offset_of(&world, entity, "#viewport")[1];
    assert!(near(end, 120.0), "two notches carry the box to {end}");
    assert_eq!(heard, [viewport]);
}

#[test]
fn trackpad_fingers_hold_their_box_from_resting_until_they_lift() {
    let (mut world, entity, demand, viewport) = tall();
    wheel(
        &mut world,
        &demand,
        FRAME,
        &[finger(WindowWheelPhase::Started, [0.0, 0.0])],
    );
    for _ in 0..2 {
        wheel(
            &mut world,
            &demand,
            FRAME,
            &[finger(WindowWheelPhase::Moved, [0.0, -10.0])],
        );
        assert_eq!(rests(&world), Vec::<u32>::new());
    }
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 20.0]);

    tick(&mut world, &demand, 0.15);
    assert_eq!(
        rests(&world),
        Vec::<u32>::new(),
        "fingers resting on the trackpad still hold the box"
    );

    wheel(
        &mut world,
        &demand,
        FRAME,
        &[finger(WindowWheelPhase::Ended, [0.0, 0.0])],
    );
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 20.0],
        "fingers that held still past the fling window do not fling"
    );
    assert_eq!(rests(&world), [viewport]);
}

#[test]
fn a_programmatic_scroll_nothing_holds_rests_on_the_frame_it_moved() {
    let (mut world, entity, _demand, viewport) = tall();
    world.resource_mut::<UiActionStream>().begin_frame();
    {
        let resources = world.resources();
        let mut stream = resources.borrow_mut::<UiActionStream>();
        let mut store = resources
            .borrow_mut::<UiDocumentStore>()
            .expect("the store is a resource");
        let state = store.get_mut(entity).expect("the canvas is mounted");
        let element = state
            .element_handle("viewport")
            .expect("the page authors the viewport");
        let moved = crate::presentation::try_presentation_set_scroll_offset(
            state,
            stream.as_deref_mut(),
            entity,
            element,
            [0.0, 40.0],
        );
        assert_eq!(moved, Ok(true));
    }
    ui_motion_frame_system(&mut world);

    let scrolls: Vec<(u32, UiEventPhase)> = world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.event == UiEventId::Scroll)
        .map(|record| (record.node, record.event.phase))
        .collect();
    assert_eq!(
        scrolls,
        [
            (viewport, UiEventPhase::Update),
            (viewport, UiEventPhase::End)
        ]
    );
}
