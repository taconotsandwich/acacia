//! How a box's scrolling comes to rest, on a clock the test drives: a finger
//! lifted while it drags flings the box on the trackpad's fling, a finger that
//! held still first leaves it where it is, and every box that moved says once
//! that it came to rest, when nothing moves or holds it any more.

use super::*;

/// 1000 pixels of content under the 100x50 viewport of `scroll_canvas`.
const TALL: &str = r#"<div id="content" style="top: 0; width: 100px; height: 1000px;"></div>"#;

/// Mount the tall page on a clock at zero, under a host that runs a frame only
/// when asked to, and answer the viewport.
pub(in crate::systems) fn tall() -> (World, acacia_core::Entity, acacia_app::FrameDemand, u32) {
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
