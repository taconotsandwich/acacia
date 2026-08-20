use super::*;

#[test]
fn walkable_area_index_is_zero() {
    let area = NavMeshArea::walkable();
    assert_eq!(area.index, 0);
    assert!((area.cost - 1.0).abs() < f32::EPSILON);
    assert_eq!(area.name, "Walkable");
}

#[test]
fn nottwalkable_area_cost_is_zero() {
    let area = NavMeshArea::not_walkable();
    assert_eq!(area.index, 1);
    assert!((area.cost - 0.0).abs() < f32::EPSILON);
    assert_eq!(area.name, "NotWalkable");
}

#[test]
fn jump_area_cost_is_two() {
    let area = NavMeshArea::jump();
    assert_eq!(area.index, 2);
    assert!((area.cost - 2.0).abs() < f32::EPSILON);
    assert_eq!(area.name, "Jump");
}

#[test]
fn built_in_areas_in_canonical_order() {
    let built = NavMeshArea::built_in();
    assert_eq!(built[0].index, AREA_WALKABLE);
    assert_eq!(built[1].index, AREA_NOT_WALKABLE);
    assert_eq!(built[2].index, AREA_JUMP);
}
