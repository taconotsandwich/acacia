//! Where a wheel report goes once the box under the pointer has no room for
//! it: on to the box holding that one along each axis the refusing box's
//! `overscroll-behavior` chains, and nowhere along an axis it contains.

use super::*;
use crate::systems::scroll::wheel::{Reach, WheelTurn, turn};
use acacia_ui_api::motion::{UIMotionHost, UIMotionPort, UIScrollMotion};
use acacia_window::WindowWheelPhase;
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
struct TestScrollTracks(Mutex<HashMap<(acacia_core::Entity, u32), UIScrollMotion>>);

impl acacia_ecs::Resource for TestScrollTracks {}

struct TestScrollMotionHost;

impl UIMotionHost for TestScrollMotionHost {
    fn collect_canvas_transition_elements(
        &self,
        _world: &World,
        _canvas: acacia_core::Entity,
        out: &mut Vec<UIElementId>,
    ) {
        out.clear();
    }
    fn reconcile_element_transitions(
        &self,
        _world: &mut World,
        _canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        _element: UIElementId,
        _reduced_motion: bool,
        _candidates: &[acacia_ui_api::motion::UITransitionCandidate],
    ) {
    }
    fn reconcile_element_animations(
        &self,
        _world: &mut World,
        _canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        _element: UIElementId,
        _reduced_motion: bool,
        _inputs: &[acacia_ui_api::motion::UIKeyframeTrackInput],
    ) {
    }
    fn flush_restyled_elements(
        &self,
        _world: &mut World,
        _canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        _elements: &[UIElementId],
    ) {
    }
    fn sync_canvas_clock(&self, _world: &mut World, _canvas: acacia_core::Entity, _clock: acacia_core::ClockId) {}
    fn clear_canvas(&self, _world: &mut World, _canvas: acacia_core::Entity) {}
    fn prune_element(&self, _world: &mut World, _canvas: acacia_core::Entity, _element: UIElementId) {}
    fn has_moving_tracks(&self, _world: &World, _canvas: acacia_core::Entity) -> bool {
        false
    }
    fn start_scroll_motion(
        &self,
        world: &World,
        canvas: acacia_core::Entity,
        _clock: acacia_core::ClockId,
        node: u32,
        motion: UIScrollMotion,
    ) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>() {
            tracks.0.lock().unwrap().insert((canvas, node), motion);
        }
    }
    fn stop_scroll_motion(&self, world: &World, canvas: acacia_core::Entity, node: u32) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>() {
            tracks.0.lock().unwrap().remove(&(canvas, node));
        }
    }
    fn scroll_motion(&self, world: &World, canvas: acacia_core::Entity, node: u32) -> Option<UIScrollMotion> {
        world
            .resources()
            .borrow::<TestScrollTracks>()?
            .0
            .lock()
            .unwrap()
            .get(&(canvas, node))
            .copied()
    }
    fn set_scroll_motion_wrote(&self, world: &World, canvas: acacia_core::Entity, node: u32, wrote: [f32; 2]) {
        if let Some(tracks) = world.resources().borrow::<TestScrollTracks>()
            && let Some(motion) = tracks.0.lock().unwrap().get_mut(&(canvas, node))
        {
            motion.wrote = wrote;
        }
    }
    fn disable_scroll_motion_merge(&self, world: &World, canvas: acacia_core::Entity, node: u32) {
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
        out: &mut Vec<(u32, UIScrollMotion)>,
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

/// The 100x50 viewport of `scroll_canvas` with 300 pixels to scroll across
/// and none down, holding an inner box under `[20, 20]` that scrolls but has
/// nowhere to go, styled by `inner_css`. Answers the inner box.
fn nested(inner_css: &str) -> (World, acacia_core::Entity, u32) {
    let content = format!(
        r#"<div id="wide" style="top: 0; width: 400px; height: 50px;"></div>
        <div id="inner" style="top: 0; width: 80px; height: 40px; overflow: scroll; {inner_css}"></div>"#
    );
    let (world, entity) = scroll_canvas("", &content);
    let inner = node_index(&world, entity, "#inner");
    (world, entity, inner)
}

/// Turn the wheel once over `node`, as a host that knows no phases reports
/// it, carrying the content by `travel`, and answer the boxes that moved.
fn wheel(
    world: &mut World,
    entity: acacia_core::Entity,
    node: u32,
    travel: [f32; 2],
) -> Vec<(acacia_core::Entity, u32, [f32; 2])> {
    let resources = world.resources();
    let mut store = resources.borrow_mut::<UIDocumentStore>().unwrap();
    turn(
        world,
        &mut store,
        &[Reach {
            canvas: entity,
            node,
            position: [20.0, 20.0],
        }],
        None,
        WheelTurn {
            phase: WindowWheelPhase::Cancelled,
            travel,
        },
        travel,
        0.0,
    )
}

#[test]
fn a_box_that_contains_its_sideways_overscroll_keeps_a_sideways_wheel_to_itself() {
    let (mut world, entity, inner) = nested("overscroll-behavior-x: contain;");
    let moved = wheel(&mut world, entity, inner, [-30.0, 0.0]);
    assert!(moved.is_empty(), "nothing behind the inner box moves: {moved:?}");
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 0.0]);
}

#[test]
fn a_box_that_contains_only_its_vertical_overscroll_hands_a_sideways_wheel_on() {
    let (mut world, entity, inner) = nested("overscroll-behavior-y: contain;");
    let viewport = node_index(&world, entity, "#viewport");
    let moved = wheel(&mut world, entity, inner, [-30.0, 0.0]);
    assert_eq!(
        moved
            .iter()
            .map(|&(canvas, node, _)| (canvas, node))
            .collect::<Vec<_>>(),
        [(entity, viewport)],
        "the box behind takes the wheel"
    );
    assert_eq!(offset_of(&world, entity, "#viewport"), [30.0, 0.0]);
}

#[test]
fn a_wheel_glide_ends_and_settles_at_its_exact_duration() {
    let (mut world, entity) = scroll_canvas(
        "",
        r#"<div id="wide" style="top: 0; width: 400px; height: 50px;"></div>"#,
    );
    install_test_scroll_motion_host(&mut world);
    let viewport = node_index(&world, entity, "#viewport");
    {
        let resources = world.resources();
        let mut store = resources.borrow_mut::<UIDocumentStore>().unwrap();
        crate::systems::scroll::wheel::turn(
            &world,
            &mut store,
            &[Reach {
                canvas: entity,
                node: viewport,
                position: [20.0, 20.0],
            }],
            None,
            WheelTurn {
                phase: WindowWheelPhase::Moved,
                travel: [-30.0, 0.0],
            },
            [-30.0, 0.0],
            0.0,
        );
    }
    let resources = world.resources();
    let mut store = resources.borrow_mut::<UIDocumentStore>().unwrap();
    let state = store.get_mut(entity).unwrap();
    assert!(crate::systems::scroll::wheel::moving(&world, entity, state, 0.09));
    let first = crate::systems::scroll::wheel::tick(&world, entity, state, 0.09);
    assert_eq!(first.len(), 1);
    crate::systems::scroll::wheel::rest::moved(state, viewport);
    let second = crate::systems::scroll::wheel::tick(&world, entity, state, 0.18);
    assert_eq!(second.len(), 1);
    assert!(!crate::systems::scroll::wheel::moving(&world, entity, state, 0.0));
    assert_eq!(
        crate::systems::scroll::wheel::rest::settle(&world, entity, state),
        vec![viewport]
    );
}
