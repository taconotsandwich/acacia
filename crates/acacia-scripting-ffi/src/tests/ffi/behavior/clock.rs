use acacia_behavior::{BehaviorClock, FEEDBACK_CAPACITY, PausePolicy};

use super::super::access::owner;
use super::super::{
    acacia_behavior_configure_clock, acacia_behavior_post_feedback, acacia_behavior_step,
};
use super::*;

type Identity = (FfiEntity, u64, u64);

const OUTCOME_KIND: u32 = 7;
const QUEUED: u8 = 0;
const STALE: u8 = 1;
const FULL: u8 = 2;

fn step_status(identity: Identity, handle: u64, clock: u8, step: u64) -> StatusCode {
    let mut yielded = blank_yield();
    acacia_behavior_step(
        identity.0,
        identity.1,
        identity.2,
        handle,
        clock,
        step,
        0.25,
        Out::from(&mut yielded),
    )
}

fn post(identity: Identity, handle: u64, execution: u64, value: u64) -> u8 {
    let (status, result) = out_value(|out| {
        acacia_behavior_post_feedback(
            identity.0,
            identity.1,
            identity.2,
            handle,
            execution,
            OUTCOME_KIND,
            value,
            out,
        )
    });
    assert_eq!(status, StatusCode::Ok);
    result
}

fn resume_running(identity: Identity, handle: u64) -> FfiBehaviorYield {
    call(|out| {
        acacia_behavior_resume_task(
            identity.0,
            identity.1,
            identity.2,
            handle,
            LayerStatus::Running as u8,
            out,
        )
    })
}

#[test]
fn native_abi_owns_the_clock_and_queues_feedback() {
    let mut world = World::new();
    let (_, ffi_entity, script_type_id, attachment_identity) = attach_script(&mut world);
    let identity = (ffi_entity, script_type_id.0, attachment_identity);

    enter_world(&mut world, |_| {
        let handle = create_behavior(
            ffi_entity,
            script_type_id,
            attachment_identity,
            &task_graph(),
        );

        let configure = |clock: u8, tick_interval, policy: u8| {
            acacia_behavior_configure_clock(
                identity.0,
                identity.1,
                identity.2,
                handle,
                clock,
                tick_interval,
                policy,
            )
        };
        let manual = BehaviorClock::Manual as u8;
        let frame = BehaviorClock::Frame as u8;
        let fixed = BehaviorClock::Fixed as u8;
        let freeze = PausePolicy::Freeze as u8;
        let catch_up = PausePolicy::CatchUp as u8;
        assert_eq!(configure(9, 1, freeze), StatusCode::InvalidArgument);
        assert_eq!(configure(frame, 1, 9), StatusCode::InvalidArgument);
        assert_eq!(configure(manual, 2, freeze), StatusCode::InvalidArgument);
        assert_eq!(configure(frame, 1, freeze), StatusCode::Ok);

        let mut refused = blank_yield();
        assert_eq!(
            acacia_behavior_tick(
                identity.0,
                identity.1,
                identity.2,
                handle,
                0.25,
                Out::from(&mut refused),
            ),
            StatusCode::InvalidArgument,
            "a script tick cannot advance a frame-driven execution"
        );
        assert_eq!(read_state(identity, handle).rejected_ticks, 1);

        let started = call(|out| {
            acacia_behavior_step(
                identity.0, identity.1, identity.2, handle, frame, 3, 0.5, out,
            )
        });
        assert_eq!(started.kind, 0);
        assert_ne!(started.execution, 0);
        assert_eq!(started.delta_time, 0.5);
        assert_eq!(resume_running(identity, handle).kind, 3);

        assert_eq!(
            step_status(identity, handle, frame, 3),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            step_status(identity, handle, fixed, 4),
            StatusCode::InvalidArgument
        );
        assert_eq!(read_state(identity, handle).rejected_ticks, 3);
        assert_eq!(
            step_status(identity, handle, 9, 4),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            read_state(identity, handle).rejected_ticks,
            3,
            "a malformed clock is not a tick"
        );

        assert_eq!(post(identity, handle, started.execution, 11), QUEUED);
        assert_eq!(post(identity, handle, started.execution + 1000, 11), STALE);
        let delivered = call(|out| {
            acacia_behavior_step(
                identity.0, identity.1, identity.2, handle, frame, 4, 0.25, out,
            )
        });
        assert_eq!(delivered.kind, 4);
        assert_eq!(delivered.execution, started.execution);
        assert_eq!(delivered.outcome_kind, OUTCOME_KIND);
        assert_eq!(delivered.outcome_value, 11);
        let leaf = call(|out| {
            acacia_behavior_continue_event(identity.0, identity.1, identity.2, handle, out)
        });
        assert_eq!(leaf.kind, 0);
        assert_eq!(leaf.execution, started.execution);
        assert_eq!(leaf.delta_time, 0.25);
        assert_eq!(resume_running(identity, handle).kind, 3);

        for value in 0..FEEDBACK_CAPACITY as u64 {
            assert_eq!(post(identity, handle, started.execution, value), QUEUED);
        }
        assert_eq!(post(identity, handle, started.execution, 99), FULL);

        assert_eq!(configure(frame, 4, catch_up), StatusCode::Ok);
        let state = read_state(identity, handle);
        assert_eq!(state.clock, frame);
        assert_eq!(state.tick_interval, 4);
        assert_eq!(
            state.tick_phase,
            owner(identity.0, identity.1, identity.2).tick_phase(4)
        );
        assert_eq!(state.pause_policy, catch_up);
    })
    .expect("bind behavior world");
}
