use super::*;

#[test]
fn each_output_requires_contiguous_participation_and_the_same_wave_field() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let mut first = WaterMotionState::default();
    let mut other = WaterMotionState::default();
    let field = |generation| std::iter::once((entity, generation));
    first.prepare(10, 0, false, field(10));
    assert!(!first.contains(entity));
    first.prepare(11, 1, true, field(10));
    assert!(first.contains(entity));
    first.prepare(11, 1, true, field(10));
    assert!(
        first.contains(entity),
        "a repeated reader must not consume history"
    );
    other.prepare(11, 0, false, field(10));
    assert!(
        !other.contains(entity),
        "another output cannot inherit validity"
    );
    first.prepare(12, 2, true, field(12));
    assert!(
        !first.contains(entity),
        "a rebuilt wave field starts at its current pose"
    );
    first.prepare(13, 3, true, field(12));
    assert!(first.contains(entity));
    first.prepare(15, 5, true, field(12));
    assert!(
        !first.contains(entity),
        "a feature participation gap cannot reuse old deformation"
    );
    first.prepare(16, 0, false, field(12));
    assert!(
        !first.contains(entity),
        "shape resets override retained typed state"
    );
}
