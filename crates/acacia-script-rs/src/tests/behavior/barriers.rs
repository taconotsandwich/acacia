use super::*;

#[test]
fn cancelling_before_the_barrier_suppresses_instantiation() {
    let mut f = Fixture::new(true, false);
    let target = f.world.spawn();
    let before = f.world.alive_count();
    let handle = f.start(0, Mode::Instantiate(target));
    f.start(1, Mode::Cancel(handle.clone()));
    f.tick(0, BehaviorPhase::Update);
    assert_eq!(handle.status(), BehaviorStatus::Cancelled);
    assert_eq!(f.world.alive_count(), before);
}

#[test]
fn a_missing_prototype_is_returned_as_data_without_faulting_the_behavior() {
    let mut f = Fixture::new(true, false);
    let target = f.world.spawn();
    f.world.despawn(target);
    let handle = f.start(0, Mode::Missing(target));
    assert!(f.tick(0, BehaviorPhase::Update).failures.is_empty());
    assert!(f.tick(0, BehaviorPhase::EndOfFrame).failures.is_empty());
    assert_eq!(handle.status(), BehaviorStatus::Completed);
}

#[test]
fn raw_instantiation_cannot_bypass_declared_allocator_access() {
    let mut f = Fixture::new(true, false);
    let target = f.world.spawn();
    let before = f.world.alive_count();
    let handle = f.start(0, Mode::RawInstantiate(target));
    assert_eq!(f.tick(0, BehaviorPhase::Update).failures.len(), 1);
    assert_eq!(
        handle.status(),
        BehaviorStatus::Faulted(BehaviorFault::Panicked)
    );
    assert_eq!(f.world.alive_count(), before);
}

#[test]
fn invalid_clock_data_faults_only_the_waiting_behavior() {
    let mut f = Fixture::new(true, false);
    let bad = f.start(0, Mode::Timer(1.0));
    f.tick(0, BehaviorPhase::Update);
    let good = f.start(1, Mode::Complete);
    f.world
        .get_resource_mut::<TimeResource>()
        .unwrap()
        .delta_time = f32::NAN;
    assert_eq!(f.tick(1, BehaviorPhase::Update).failures.len(), 1);
    assert_eq!(
        bad.status(),
        BehaviorStatus::Faulted(BehaviorFault::InvalidWait)
    );
    assert_eq!(good.status(), BehaviorStatus::Completed);
}
