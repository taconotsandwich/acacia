use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn event_can_be_constructed() {
    let event = OffMeshLinkTraversal {
        entity: Entity::new(1, 1),
        link_start: Vec3::ZERO,
        link_end: Vec3::new(0.0, 0.0, 5.0),
        tag: "jump".to_string(),
        bidirectional: false,
    };
    assert_eq!(event.tag, "jump");
    assert!(!event.bidirectional);
}
