use super::*;
use crate::script_commands::overlays::typed_overlay_capacity;

const KEYS: [&str; 2] = ["test.capacity.first", "test.capacity.second"];

/// One dispatch that writes both keys of each of `entities`, twice.
fn dispatch(entities: &[Entity]) {
    begin_script_overlay();
    for pass in 0..2_usize {
        for (index, &entity) in entities.iter().enumerate() {
            for (offset, key) in KEYS.into_iter().enumerate() {
                overlay_record_value(entity, key, index * 4 + offset * 2 + pass);
            }
        }
    }
    for (index, &entity) in entities.iter().enumerate() {
        for (offset, key) in KEYS.into_iter().enumerate() {
            let newest = overlay_read_value(entity, key, |value: &usize| *value);
            assert_eq!(newest, Some(index * 4 + offset * 2 + 1));
        }
    }
    end_script_overlay();
}

#[test]
fn dispatches_over_other_entities_keep_no_more_overlay_room_than_the_largest_needs() {
    let mut world = setup();
    let entities: Vec<Entity> = (0..4096).map(|_| world.spawn()).collect();
    dispatch(&entities[..64]);
    let room = typed_overlay_capacity();
    for written in entities.chunks(64) {
        dispatch(written);
        assert_eq!(overlay_read_value(written[0], KEYS[0], |value: &usize| *value), None);
        assert_eq!(typed_overlay_capacity(), room);
    }
}
