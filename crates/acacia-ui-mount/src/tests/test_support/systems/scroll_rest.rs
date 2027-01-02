//! How a box's scrolling comes to rest, on a clock the test drives: a finger
//! lifted while it drags flings the box on the trackpad's fling, a finger that
//! held still first leaves it where it is, and every box that moved says once
//! that it came to rest, when nothing moves or holds it any more.

use super::*;

/// 1000 pixels of content under the 100x50 viewport of `scroll_canvas`.
pub const TALL: &str = r#"<div id="content" style="top: 0; width: 100px; height: 1000px;"></div>"#;

/// Mount the tall page on a clock at zero, under a host that runs a frame only
/// when asked to, and answer the viewport.
pub fn tall() -> (World, acacia_core::Entity, acacia_app::FrameDemand, acacia_core::Entity) {
    let (mut world, entity) = scroll_canvas("", TALL);
    world.insert_resource(acacia_app::engine::TimeState::new().into_time());
    let demand = acacia_app::FrameDemand::new(
        acacia_app::FrameUpdateMode::OnDemand,
        acacia_app::FrameRenderMode::OnDemand,
    );
    world.insert_resource(demand.clone());
    let viewport = node_index(&world, entity, "#viewport");
    (world, entity, demand, viewport)
}
