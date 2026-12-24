//! How a box's scrolling comes to rest, on a clock the test drives: a finger
//! lifted while it drags flings the box on the trackpad's fling, a finger that
//! held still first leaves it where it is, and every box that moved says once
//! that it came to rest, when nothing moves or holds it any more.

use super::*;
use crate::action_events::UIActionQueueExt;

#[test]
fn a_programmatic_scroll_nothing_holds_rests_on_the_frame_it_moved() {
    let (mut world, entity, _demand, viewport) = tall();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    world
        .resource_scope::<acacia_events::EngineEventQueue, _>(|world, mut queue| {
            crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
                let mut stream = crate::action_events::UIActionSink::new(&mut queue);
                let element = state
                    .element_handle(world, "viewport")
                    .expect("the page authors the viewport");
                let moved = crate::presentation::try_presentation_set_scroll_offset(
                    world,
                    state,
                    Some(&mut stream),
                    entity,
                    element,
                    [0.0, 40.0],
                );
                assert_eq!(moved, Ok(true));
            });
        })
        .expect("EngineEventQueue resource must be installed");
    ui_motion_frame_system(&mut world);

    let scrolls: Vec<(Entity, UIEventPhase)> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.event == UIEventId::Scroll)
        .map(|record| (record.node, record.event.phase))
        .collect();
    assert_eq!(
        scrolls,
        [(viewport, UIEventPhase::Update), (viewport, UIEventPhase::End)]
    );
}

use crate::test_support::systems::scroll_rest::tall;
