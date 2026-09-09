use super::*;

#[test]
fn disabled_owners_pause_timers_and_resume_once_enabled() {
    let mut f = Fixture::new(true, false);
    let handle = f.start(0, Mode::Timer(0.5));
    f.tick(0, BehaviorPhase::Update);
    crate::lifecycle::states_mut(&mut f.world).set_enabled(f.entities[0], f.columns[0], false);
    for frame in 1..10 {
        f.tick(frame, BehaviorPhase::Update);
    }
    crate::lifecycle::states_mut(&mut f.world).set_enabled(f.entities[0], f.columns[0], true);
    f.tick(10, BehaviorPhase::Update);
    assert_eq!(handle.status(), BehaviorStatus::Running);
    f.tick(11, BehaviorPhase::Update);
    assert_eq!(handle.status(), BehaviorStatus::Completed);
}
#[test]
fn a_behavior_can_disable_itself_without_running_its_continuation() {
    let mut f = Fixture::new(true, false);
    let handle = f.start(0, Mode::Disable);
    f.tick(0, BehaviorPhase::Update);
    f.tick(1, BehaviorPhase::Update);
    assert_eq!(f.state(0).value, 0);
    crate::lifecycle::states_mut(&mut f.world).set_enabled(f.entities[0], f.columns[0], true);
    f.tick(2, BehaviorPhase::Update);
    assert_eq!(handle.status(), BehaviorStatus::Completed);
    assert_eq!(f.state(0).value, 1);
}
#[test]
fn cancellation_despawn_and_store_cloning_do_not_resume_old_executions() {
    let mut f = Fixture::new(true, false);
    let handle = f.start(0, Mode::Timer(100.0));
    let cloned = f
        .world
        .get_component::<Behaviors>(f.entities[0])
        .unwrap()
        .clone();
    assert!(cloned.is_empty());
    handle.cancel();
    f.tick(0, BehaviorPhase::Update);
    assert_eq!(f.state(0).step, 0);
    let handle = f.start(0, Mode::Timer(100.0));
    f.world.despawn(f.entities[0]);
    assert_eq!(handle.status(), BehaviorStatus::Cancelled);
}
#[test]
fn owner_removal_cancels_and_replacement_gets_a_new_attachment() {
    let mut f = Fixture::new(true, false);
    let handle = f.start(0, Mode::Timer(100.0));
    f.tick(0, BehaviorPhase::Update);
    f.world
        .remove_component_by_id(f.entities[0], f.columns[0])
        .unwrap();
    assert_eq!(handle.status(), BehaviorStatus::Cancelled);
    f.world
        .add_boxed_component_by_id(f.entities[0], f.columns[0], Box::new(Left::default()))
        .unwrap();
    let next = f.start(0, Mode::Complete);
    f.tick(1, BehaviorPhase::Update);
    assert_eq!(next.status(), BehaviorStatus::Completed);
    assert_eq!(handle.status(), BehaviorStatus::Cancelled);
}
