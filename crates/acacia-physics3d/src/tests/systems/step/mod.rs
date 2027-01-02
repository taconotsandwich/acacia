use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector3};

use crate::resources::ForceBuffer3D;

#[test]
fn force_buffer_drained_after_step() {
    let mut buffer = ForceBuffer3D::new();
    let entity = Entity::new(1, 1);
    buffer.add_force(entity, Vector3::UNIT_X);
    assert_eq!(buffer.len(), 1);

    let entries = buffer.drain();
    assert_eq!(entries.len(), 1);
    assert!(buffer.is_empty());
}
