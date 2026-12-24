/// Route one frame holding exactly `keys`. The window reports the pointer it
/// must report for a frame to be routed at all, parked away from everything, so
/// the only thing this frame states is which keys are down.
pub fn hold_keys(world: &mut World, keys: &[&str]) {
    let mut frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, AWAY_FROM_EVERYTHING, &[]);
    window_keys(world, PRIMARY_WINDOW_ID, keys);
    route_frame(world);
}

/// Press `key` with `held` down, then let `key` go. A key that never lifts
/// never goes down again, so the frame that releases it is what lets the next
/// tap be a tap.
pub fn tap_key(world: &mut World, held: &[&str], key: &str) {
    let mut down: Vec<&str> = held.to_vec();
    down.push(key);
    hold_keys(world, &down);
    hold_keys(world, held);
}

/// Tap Tab with nothing else down.
pub fn tab_key(world: &mut World) {
    tap_key(world, &[], "Tab");
}

pub fn an_element_naming_a_place_takes_it_ahead_of_the_written_order() {
    let (mut world, canvas) = navigation_world(TAB_PAGE);
    let promoted = node_index(&world, canvas, "#promoted");

    tab_key(&mut world);
    assert_eq!(
        focused(&world, canvas),
        Some(promoted),
        "the element naming a place should come before every element that named none, \
         however late it was written"
    );
}

pub(crate) const AWAY_FROM_EVERYTHING: [f32; 2] = [190.0, 95.0];
