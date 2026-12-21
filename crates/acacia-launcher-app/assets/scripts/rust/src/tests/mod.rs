use super::*;

#[test]
fn wire_to_entity_decodes_live_and_zero_bits() {
    assert_eq!(wire_to_entity(0), Entity::PLACEHOLDER);
    assert_eq!(wire_to_entity((3_u64 << 32) | 11), Entity::new(11, 3));
}
