use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn active_ids_track_empty_boundary_and_threshold() {
    let mut archetypes = Archetypes::new();
    assert!(archetypes.active_ids().is_empty());
    assert!(!archetypes.should_scan_active(0));
    assert!(archetypes.should_scan_active(1));

    archetypes.push_empty_row(Entity::new(1, 1));
    archetypes.push_empty_row(Entity::new(2, 1));
    assert_eq!(archetypes.active_ids(), &[ArchetypeId::EMPTY]);
    assert!(!archetypes.should_scan_active(2));
    assert!(archetypes.should_scan_active(3));

    archetypes.swap_remove_row(ArchetypeId::EMPTY, 0);
    assert_eq!(archetypes.active_ids(), &[ArchetypeId::EMPTY]);
    archetypes.swap_remove_row(ArchetypeId::EMPTY, 0);
    assert!(archetypes.active_ids().is_empty());

    archetypes.push_empty_row(Entity::new(3, 1));
    assert_eq!(archetypes.active_ids(), &[ArchetypeId::EMPTY]);
    assert_eq!(archetypes.clone_deep().active_ids(), archetypes.active_ids());
}
