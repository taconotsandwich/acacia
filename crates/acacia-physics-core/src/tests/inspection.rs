use acacia_app::App;
use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};

use super::*;

#[test]
fn registered_physics_provider_combines_2d_and_3d_readers_and_step_timings() {
    let mut app = App::new();
    configure_physics_inspection(&mut app.world, |state| {
        state.register_2d(Arc::new(|_world, step| {
            Some(PhysicsDimensionInspection {
                dimension: 2,
                active_bodies: 3,
                sleeping_bodies: 1,
                total_bodies: 4,
                colliders: 5,
                joints: 1,
                step,
                worlds: Vec::new(),
            })
        }));
        state.register_3d(Arc::new(|_world, step| {
            Some(PhysicsDimensionInspection {
                dimension: 3,
                active_bodies: 7,
                sleeping_bodies: 2,
                total_bodies: 9,
                colliders: 10,
                joints: 3,
                step,
                worlds: Vec::new(),
            })
        }));
        state.record_phase(PhysicsDimension::Dim2, PhysicsPhase::Solve, 120);
        state.record_phase(PhysicsDimension::Dim3, PhysicsPhase::Cleanup, 40);
        state.record_phase(PhysicsDimension::Dim3, PhysicsPhase::Solve, 250);
    });
    let registry = InspectionRegistry::from_world(&app.world);
    assert!(registry.domains().contains(&PHYSICS_INSPECTION_DOMAIN));

    let session = PlaySessionId::fresh();
    let reply = registry
        .answer_capture(
            Some(session),
            2,
            InspectionRequest {
                session,
                domain: PHYSICS_INSPECTION_DOMAIN.to_owned(),
                query: Vec::new(),
            },
            &app.world,
        )
        .expect("physics capture succeeds");
    let snapshot = decode_physics_inspection(&reply.records[0].payload).unwrap();
    let dim2 = snapshot.dim2.expect("2d present");
    let dim3 = snapshot.dim3.expect("3d present");
    assert_eq!(dim2.active_bodies, 3);
    assert_eq!(dim2.sleeping_bodies, 1);
    assert_eq!(dim2.step.steps, 1);
    assert_eq!(dim2.step.solve_us, 120);
    assert_eq!(dim3.total_bodies, 9);
    assert_eq!(dim3.joints, 3);
    assert_eq!(dim3.step.cleanup_us, 40);
    assert_eq!(dim3.step.solve_us, 250);
    assert_eq!(dim3.step.total_us, 290);
}
