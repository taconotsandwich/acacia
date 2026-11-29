use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use acacia_ecs::{Phase, Resource, system::param::ResMut};
use acacia_editor_runtime::test_support::enter_with;

use super::*;

struct InstalledCounter(u32);
impl Resource for InstalledCounter {}

fn update_counter(mut counter: ResMut<InstalledCounter>) {
    counter.0 += 1;
}

#[test]
fn installed_services_run_in_the_same_loaded_play_world() {
    crate::initialize_editor_registry();
    let project = physics_project();
    let mut backend = RuntimePlayBackend::new(LINKED);
    let installed = Arc::new(AtomicUsize::new(0));
    let observed = installed.clone();
    enter_with(
        &mut backend,
        &falling_body_world(10.0),
        project.path(),
        move |app| {
            observed.fetch_add(1, Ordering::SeqCst);
            app.world.insert_resource(InstalledCounter(41));
            app.add_system(Phase::Update, update_counter);
            Ok(())
        },
    )
    .unwrap();

    assert_eq!(installed.load(Ordering::SeqCst), 1);
    assert_eq!(body_y(&backend.snapshot().unwrap()), 10.0);
    backend.step(1).unwrap();
    assert!(body_y(&backend.snapshot().unwrap()) < 10.0);
    assert_eq!(
        backend
            .play_session()
            .unwrap()
            .world()
            .resource::<InstalledCounter>()
            .0,
        42
    );
    backend.exit().unwrap();
    assert!(!backend.is_active());
}

#[test]
fn an_active_session_rejects_installation_without_invoking_it() {
    crate::initialize_editor_registry();
    let project = physics_project();
    let mut backend = RuntimePlayBackend::new(LINKED);
    backend
        .enter(&falling_body_world(10.0), project.path())
        .unwrap();
    let mut invoked = false;
    let error = enter_with(
        &mut backend,
        &falling_body_world(20.0),
        project.path(),
        |_| {
            invoked = true;
            Ok(())
        },
    )
    .unwrap_err();
    assert!(matches!(error, PlayError::AlreadyActive));
    assert!(!invoked);
    assert_eq!(body_y(&backend.snapshot().unwrap()), 10.0);
    backend.step(1).unwrap();
    assert!(body_y(&backend.snapshot().unwrap()) < 10.0);
    backend.exit().unwrap();
}
