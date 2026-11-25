use acacia_behavior::ExecutionPhase;

use super::super::{acacia_behavior_cancel, acacia_behavior_set_paused, acacia_behavior_stop};
use super::*;

#[test]
fn native_abi_stop_pause_and_cleanup_follow_the_execution_contract() {
    let mut world = World::new();
    let (entity, ffi_entity, script_type_id, attachment_identity) = attach_script(&mut world);
    let identity = (ffi_entity, script_type_id.0, attachment_identity);

    enter_world(&mut world, |_| {
        let handle = create_behavior(
            ffi_entity,
            script_type_id,
            attachment_identity,
            &task_graph(),
        );

        let started =
            call(|out| acacia_behavior_tick(identity.0, identity.1, identity.2, handle, 0.1, out));
        assert_eq!(started.kind, 0);
        assert_ne!(started.execution, 0);
        assert_eq!(started.just_entered, 1);
        let running = call(|out| {
            acacia_behavior_resume_task(
                identity.0,
                identity.1,
                identity.2,
                handle,
                LayerStatus::Running as u8,
                out,
            )
        });
        assert_eq!(running.kind, 3);

        assert_eq!(
            acacia_behavior_set_paused(identity.0, identity.1, identity.2, handle, 1),
            StatusCode::Ok
        );
        assert_eq!(read_state(identity, handle).paused, 1);
        let frozen =
            call(|out| acacia_behavior_tick(identity.0, identity.1, identity.2, handle, 0.1, out));
        assert_eq!(frozen.kind, 3, "a paused execution does not evaluate");
        assert_eq!(
            acacia_behavior_set_paused(identity.0, identity.1, identity.2, handle, 0),
            StatusCode::Ok
        );
        let resumed =
            call(|out| acacia_behavior_tick(identity.0, identity.1, identity.2, handle, 0.1, out));
        assert_eq!(resumed.execution, started.execution);
        assert_eq!(resumed.just_entered, 0);
        assert_eq!(
            acacia_behavior_cancel(identity.0, identity.1, identity.2, handle),
            StatusCode::Ok
        );

        let mut rejected = blank_yield();
        assert_eq!(
            acacia_behavior_stop(
                identity.0,
                identity.1,
                identity.2,
                handle,
                ExitCause::OwnerLost as u8,
                Out::from(&mut rejected),
            ),
            StatusCode::InvalidArgument
        );

        let exited = call(|out| {
            acacia_behavior_stop(
                identity.0,
                identity.1,
                identity.2,
                handle,
                ExitCause::Disabled as u8,
                out,
            )
        });
        assert_eq!(exited.kind, 2);
        assert_eq!(exited.execution, started.execution);
        assert_eq!(exited.status, LayerStatus::Running as u8);
        assert_eq!(exited.cause, ExitCause::Disabled as u8);
        let stopped = call(|out| {
            acacia_behavior_continue_event(identity.0, identity.1, identity.2, handle, out)
        });
        assert_eq!(stopped.kind, 3);
        assert_eq!(
            read_state(identity, handle).phase,
            ExecutionPhase::Stopped as u8
        );
        let mut refused = blank_yield();
        assert_eq!(
            acacia_behavior_tick(
                identity.0,
                identity.1,
                identity.2,
                handle,
                0.1,
                Out::from(&mut refused),
            ),
            StatusCode::InvalidArgument
        );
    })
    .expect("bind behavior world");

    let released = remove_owner_instances(
        &mut world,
        BehaviorOwner::new(entity, script_type_id.0, attachment_identity),
    );
    assert_eq!(released.instances, 1);
    assert!(released.exits.is_empty());
}
