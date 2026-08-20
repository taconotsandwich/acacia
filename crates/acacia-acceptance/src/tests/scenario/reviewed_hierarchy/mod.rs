
use super::*;

#[test]
fn normalized_world_remainder_excludes_the_moved_camera_subtree() {
    let before = expected::initial_state().world;
    let after = expected::moved_camera_state().world;
    assert_eq!(
        normalized_world_remainder(&before).unwrap(),
        normalized_world_remainder(&after).unwrap()
    );
}
