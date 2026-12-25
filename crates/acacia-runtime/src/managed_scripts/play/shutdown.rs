use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use super::ManagedPlayShutdownError;
use super::detach::{detach_all_managed_scripts, drain_managed_reference_handles};
use super::session::{
    begin_managed_play_shutdown, finish_managed_play_shutdown, invoke_managed_play_exit, remove_managed_play_resources,
    reset_native_play_administrative_state, shutdown_managed_play_runtime, stop_native_play_services,
    validate_managed_play_owner,
};

/// Ends the play session `world` owns and returns how many scripts it ended.
///
/// A teardown refused before its first step leaves the session and its live
/// scripts as they are, to be tried again. One that ran leaves no live script,
/// even when it failed, and puts back the scripts a failed setup or reload saved.
pub fn teardown_managed_play(world: &mut acacia_ecs::World) -> Result<usize, super::ManagedPlayError> {
    validate_managed_play_owner(world, "tear down managed play").map_err(super::ManagedPlayError::InvalidPlayOwner)?;
    if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world)
        && world
            .get_resource::<acacia_scripting_core::managed_dispatch::ActiveManagedDispatchSerial>()
            .is_some()
    {
        return Err(super::ManagedPlayError::PoisonedTeardownDuringActiveDispatch);
    }
    begin_managed_play_shutdown(world).map_err(super::ManagedPlayError::BeginShutdown)?;
    // The session keeps its own copy: when the sequence fails the session goes on,
    // and its next teardown removes these placeholders too.
    #[cfg(not(target_arch = "wasm32"))]
    let retry_snapshot = super::session::held_retry_snapshot(world);
    let outcome = if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world) {
        teardown_poisoned_managed_play(world)
    } else {
        run_managed_play_shutdown_sequence(
            world,
            ManagedPlayShutdownSteps::<acacia_ecs::World, usize> {
                stop_services: Box::new(stop_native_play_services),
                teardown_gameplay: Box::new(|world| {
                    drain_managed_reference_handles(world)?;
                    Ok(detach_all_managed_scripts(world)?)
                }),
                recover_gameplay: Box::new(|world| discard_managed_play_gameplay(world).map(|_| ())),
                stop_reactivated_services: Box::new(stop_native_play_services),
                reset_native_state: Box::new(|world| {
                    acacia_script_cs::ffi::script::reset_script_packet_storage(world)
                        .map_err(ManagedPlayShutdownError::ResetPacketStorage)?;
                    reset_native_play_administrative_state(world)
                }),
                invoke_managed_exit: Box::new(invoke_managed_play_exit),
                shutdown_runtime: Box::new(shutdown_managed_play_runtime),
                complete: Box::new(complete_managed_play_shutdown),
            },
        )
    };
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(retry_snapshot) = retry_snapshot {
        retry_snapshot.restore(world);
    }
    outcome.map_err(super::ManagedPlayError::ShutdownSequence)
}

type ManagedPlayShutdownStep<'a, C, E = ManagedPlayShutdownError> = Box<dyn FnOnce(&mut C) -> Result<(), E> + 'a>;
type ManagedPlayTeardownStep<'a, C, T, E = ManagedPlayShutdownError> = Box<dyn FnOnce(&mut C) -> Result<T, E> + 'a>;

pub(super) struct ManagedPlayShutdownSteps<'a, C, T, E = ManagedPlayShutdownError> {
    pub(super) stop_services: ManagedPlayShutdownStep<'a, C, E>,
    pub(super) teardown_gameplay: ManagedPlayTeardownStep<'a, C, T, E>,
    pub(super) recover_gameplay: ManagedPlayShutdownStep<'a, C, E>,
    pub(super) stop_reactivated_services: ManagedPlayShutdownStep<'a, C, E>,
    pub(super) reset_native_state: ManagedPlayShutdownStep<'a, C, E>,
    pub(super) invoke_managed_exit: ManagedPlayShutdownStep<'a, C, E>,
    pub(super) shutdown_runtime: ManagedPlayShutdownStep<'a, C, E>,
    pub(super) complete: ManagedPlayShutdownStep<'a, C, E>,
}

pub(super) trait ShutdownSequenceError: std::fmt::Display + Sized {
    fn additional_panic(stage: &'static str) -> Self;
    fn combine(errors: Vec<Self>) -> Self;
}

impl ShutdownSequenceError for ManagedPlayShutdownError {
    fn additional_panic(stage: &'static str) -> Self {
        Self::AdditionalPanic { stage }
    }

    fn combine(errors: Vec<Self>) -> Self {
        Self::combine(errors)
    }
}

#[cfg(test)]
impl ShutdownSequenceError for String {
    fn additional_panic(stage: &'static str) -> Self {
        format!("additional panic while {stage}")
    }

    fn combine(errors: Vec<Self>) -> Self {
        errors.join("; ")
    }
}

pub(super) fn run_managed_play_shutdown_sequence<C, T, E: ShutdownSequenceError>(
    context: &mut C,
    steps: ManagedPlayShutdownSteps<'_, C, T, E>,
) -> Result<T, E> {
    let ManagedPlayShutdownSteps {
        stop_services,
        teardown_gameplay,
        recover_gameplay,
        stop_reactivated_services,
        reset_native_state,
        invoke_managed_exit,
        shutdown_runtime,
        complete,
    } = steps;
    let mut errors = Vec::new();
    let mut first_panic: Option<Box<dyn std::any::Any + Send>> = None;
    let mut result = None;
    let initial_stop_failed = !run_managed_play_shutdown_step(
        context,
        "stopping managed play services",
        &mut errors,
        &mut first_panic,
        stop_services,
    );
    let teardown_failed = if initial_stop_failed {
        true
    } else {
        match catch_unwind(AssertUnwindSafe(|| teardown_gameplay(context))) {
            Ok(Ok(value)) => {
                result = Some(value);
                false
            }
            Ok(Err(error)) => {
                errors.push(error);
                true
            }
            Err(payload) => {
                record_managed_play_shutdown_panic(
                    "tearing down managed gameplay",
                    payload,
                    &mut errors,
                    &mut first_panic,
                );
                true
            }
        }
    };

    let recovery_failed = if teardown_failed {
        !run_managed_play_shutdown_step(
            context,
            "discarding managed gameplay after teardown failure",
            &mut errors,
            &mut first_panic,
            recover_gameplay,
        )
    } else {
        false
    };
    let post_stop_failed = !run_managed_play_shutdown_step(
        context,
        "stopping services reactivated during managed callbacks",
        &mut errors,
        &mut first_panic,
        stop_reactivated_services,
    );
    if recovery_failed || post_stop_failed {
        return finish_managed_play_shutdown_failure(errors, first_panic);
    }

    if !run_managed_play_shutdown_step(
        context,
        "resetting native managed play state",
        &mut errors,
        &mut first_panic,
        reset_native_state,
    ) {
        return finish_managed_play_shutdown_failure(errors, first_panic);
    }
    if !run_managed_play_shutdown_step(
        context,
        "invoking managed play exit",
        &mut errors,
        &mut first_panic,
        invoke_managed_exit,
    ) {
        return finish_managed_play_shutdown_failure(errors, first_panic);
    }
    if !run_managed_play_shutdown_step(
        context,
        "shutting down the managed runtime",
        &mut errors,
        &mut first_panic,
        shutdown_runtime,
    ) {
        return finish_managed_play_shutdown_failure(errors, first_panic);
    }
    if !run_managed_play_shutdown_step(
        context,
        "completing managed play shutdown",
        &mut errors,
        &mut first_panic,
        complete,
    ) {
        return finish_managed_play_shutdown_failure(errors, first_panic);
    }

    match (first_panic, errors.is_empty()) {
        (Some(payload), _) => resume_unwind(payload),
        (None, true) => Ok(result.expect("successful managed play teardown produced no result")),
        (None, false) => Err(E::combine(errors)),
    }
}

fn run_managed_play_shutdown_step<C, E: ShutdownSequenceError>(
    context: &mut C,
    label: &'static str,
    errors: &mut Vec<E>,
    first_panic: &mut Option<Box<dyn std::any::Any + Send>>,
    step: impl FnOnce(&mut C) -> Result<(), E>,
) -> bool {
    match catch_unwind(AssertUnwindSafe(|| step(context))) {
        Ok(Ok(())) => true,
        Ok(Err(error)) => {
            errors.push(error);
            false
        }
        Err(payload) => {
            record_managed_play_shutdown_panic(label, payload, errors, first_panic);
            false
        }
    }
}

fn record_managed_play_shutdown_panic<E: ShutdownSequenceError>(
    label: &'static str,
    payload: Box<dyn std::any::Any + Send>,
    errors: &mut Vec<E>,
    first_panic: &mut Option<Box<dyn std::any::Any + Send>>,
) {
    if first_panic.is_none() {
        *first_panic = Some(payload);
    } else {
        let error = E::additional_panic(label);
        tracing::error!(%error);
        errors.push(error);
    }
}

fn finish_managed_play_shutdown_failure<T, E: ShutdownSequenceError>(
    errors: Vec<E>,
    panic: Option<Box<dyn std::any::Any + Send>>,
) -> Result<T, E> {
    if let Some(payload) = panic {
        if !errors.is_empty() {
            let summary = errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
            tracing::error!(
                errors = %summary,
                "managed play shutdown stopped while recovering from a gameplay teardown panic"
            );
        }
        resume_unwind(payload);
    }
    Err(E::combine(errors))
}

fn discard_managed_play_gameplay(world: &mut acacia_ecs::World) -> Result<usize, ManagedPlayShutdownError> {
    acacia_script_cs::systems::discard_script_commands(world);
    let discarded = acacia_script_cs::ffi::script::discard_all_managed_script_storage(world);
    acacia_scripting_core::script_teardown::discard_all_reference_handles(world);
    world.remove_resource::<acacia_script_cs::systems::ScriptDispatchIndex>();
    Ok(discarded)
}

fn complete_managed_play_shutdown(world: &mut acacia_ecs::World) -> Result<(), ManagedPlayShutdownError> {
    acacia_scripting_core::managed_dispatch::reset_managed_dispatch_after_play_exit(world);
    finish_managed_play_shutdown(world)?;
    #[cfg(feature = "acacia-input")]
    if let Some(mut input) = world.get_resource_mut::<acacia_input::Input>() {
        let input = acacia_input::engine::InputState::of_mut(&mut input);
        #[cfg(feature = "input-maps")]
        input.end_play();
        #[cfg(not(feature = "input-maps"))]
        input.set_text_input_claimed(false);
    }
    remove_managed_play_resources(world);
    Ok(())
}

fn teardown_poisoned_managed_play(world: &mut acacia_ecs::World) -> Result<usize, ManagedPlayShutdownError> {
    run_managed_play_shutdown_sequence(
        world,
        ManagedPlayShutdownSteps::<acacia_ecs::World, usize> {
            stop_services: Box::new(stop_native_play_services),
            teardown_gameplay: Box::new(discard_managed_play_gameplay),
            recover_gameplay: Box::new(|world| discard_managed_play_gameplay(world).map(|_| ())),
            stop_reactivated_services: Box::new(stop_native_play_services),
            reset_native_state: Box::new(|world| {
                acacia_script_cs::ffi::script::reset_script_packet_storage(world)
                    .map_err(ManagedPlayShutdownError::ResetPacketStorage)?;
                reset_native_play_administrative_state(world)
            }),
            invoke_managed_exit: Box::new(invoke_managed_play_exit),
            shutdown_runtime: Box::new(shutdown_managed_play_runtime),
            complete: Box::new(complete_managed_play_shutdown),
        },
    )
}
