use acacia_app::{FrameDemand, FrameRenderMode, FrameUpdateMode};
use acacia_ecs::World;
use acacia_window::SystemPreferences;

use crate::event_loop::system_preferences::{publish, windows_text_scale};

fn on_demand_world() -> World {
    let mut world = World::new();
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    demand.take_work();
    world.insert_resource(demand);
    world
}

fn frame_requested(world: &World) -> bool {
    let demand = world.resource::<FrameDemand>();
    demand.has_update_work() && demand.has_render_work()
}

const LARGER: SystemPreferences = SystemPreferences {
    text_scale: Some(1.5),
    reduced_motion: Some(true),
};

#[test]
fn new_settings_reach_the_app_and_ask_for_a_frame() {
    let mut world = on_demand_world();

    publish(&mut world, LARGER);

    assert_eq!(*world.resource::<SystemPreferences>(), LARGER);
    assert!(frame_requested(&world));
}

#[test]
fn settings_the_app_holds_ask_for_no_frame() {
    let mut world = on_demand_world();
    publish(&mut world, LARGER);
    world.resource::<FrameDemand>().take_work();

    publish(&mut world, LARGER);

    assert!(!frame_requested(&world));
}

#[test]
fn a_changed_setting_replaces_the_one_the_app_holds() {
    let mut world = on_demand_world();
    publish(&mut world, LARGER);
    world.resource::<FrameDemand>().take_work();
    let calmer = SystemPreferences {
        reduced_motion: Some(false),
        ..LARGER
    };

    publish(&mut world, calmer);

    assert_eq!(*world.resource::<SystemPreferences>(), calmer);
    assert!(frame_requested(&world));
}

#[test]
fn an_app_without_frame_demand_still_takes_the_settings() {
    let mut world = World::new();

    publish(&mut world, LARGER);

    assert_eq!(*world.resource::<SystemPreferences>(), LARGER);
}

#[test]
fn a_windows_percentage_in_the_offered_range_states_its_scale() {
    assert_eq!(windows_text_scale(100), Some(1.0));
    assert_eq!(windows_text_scale(150), Some(1.5));
    assert_eq!(windows_text_scale(225), Some(2.25));
    for outside in [0, 99, 226, u32::MAX] {
        assert_eq!(windows_text_scale(outside), None, "a percentage of {outside}");
    }
}
