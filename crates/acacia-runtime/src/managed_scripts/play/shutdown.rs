use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use super::detach::{detach_all_managed_scripts, drain_managed_reference_handles};
use super::session::{
    begin_managed_play_shutdown, finish_managed_play_shutdown, invoke_managed_play_exit,
    remove_managed_play_resources, reset_native_play_administrative_state,
    shutdown_managed_play_runtime, stop_native_play_services, validate_managed_play_owner,
};

pub fn teardown_managed_play(world: &mut acacia_ecs::World) -> Result<usize, String> {
    validate_managed_play_owner(world, "tear down managed play")?;
    if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world)
        && world
            .get_resource::<acacia_scripting_core::managed_dispatch::ActiveManagedDispatchSerial>()
            .is_some()
    {
        return Err("poisoned managed play teardown cannot run during active dispatch".to_string());
    }
    begin_managed_play_shutdown(world)?;
    if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world) {
        teardown_poisoned_managed_play(world)
    } else {
        run_managed_play_shutdown_sequence(
            world,
            |world| stop_native_play_services(world),
            |world| {
                drain_managed_reference_handles(world)?;
                detach_all_managed_scripts(world)
            },
            |world| discard_managed_play_gameplay(world).map(|_| ()),
            |world| stop_native_play_services(world),
            |world| {
                acacia_scripting::ffi::script::reset_script_packet_storage(world)?;
                reset_native_play_administrative_state()
            },
            |world| invoke_managed_play_exit(world),
            |world| shutdown_managed_play_runtime(world),
            |world| complete_managed_play_shutdown(world),
        )
    }
}

pub(super) fn run_managed_play_shutdown_sequence<C, T>(
    context: &mut C,
    stop_services: impl FnOnce(&mut C) -> Result<(), String>,
    teardown_gameplay: impl FnOnce(&mut C) -> Result<T, String>,
    recover_gameplay: impl FnOnce(&mut C) -> Result<(), String>,
    stop_reactivated_services: impl FnOnce(&mut C) -> Result<(), String>,
    reset_native_state: impl FnOnce(&mut C) -> Result<(), String>,
    invoke_managed_exit: impl FnOnce(&mut C) -> Result<(), String>,
    shutdown_runtime: impl FnOnce(&mut C) -> Result<(), String>,
    complete: impl FnOnce(&mut C) -> Result<(), String>,
) -> Result<T, String> {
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
        (None, false) => Err(errors.join("; ")),
    }
}

fn run_managed_play_shutdown_step<C>(
    context: &mut C,
    label: &'static str,
    errors: &mut Vec<String>,
    first_panic: &mut Option<Box<dyn std::any::Any + Send>>,
    step: impl FnOnce(&mut C) -> Result<(), String>,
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

fn record_managed_play_shutdown_panic(
    label: &'static str,
    payload: Box<dyn std::any::Any + Send>,
    errors: &mut Vec<String>,
    first_panic: &mut Option<Box<dyn std::any::Any + Send>>,
) {
    if first_panic.is_none() {
        *first_panic = Some(payload);
    } else {
        let error = format!("additional panic while {label}");
        tracing::error!(%error);
        errors.push(error);
    }
}

fn finish_managed_play_shutdown_failure<T>(
    errors: Vec<String>,
    panic: Option<Box<dyn std::any::Any + Send>>,
) -> Result<T, String> {
    if let Some(payload) = panic {
        if !errors.is_empty() {
            tracing::error!(
                errors = %errors.join("; "),
                "managed play shutdown stopped while recovering from a gameplay teardown panic"
            );
        }
        resume_unwind(payload);
    }
    Err(errors.join("; "))
}

fn discard_managed_play_gameplay(world: &mut acacia_ecs::World) -> Result<usize, String> {
    acacia_scripting::systems::discard_script_commands();
    let discarded = acacia_scripting::ffi::script::discard_all_managed_script_storage(world);
    acacia_scripting_core::script_teardown::discard_all_reference_handles(world);
    world.remove_resource::<acacia_scripting::systems::ScriptDispatchIndex>();
    Ok(discarded)
}

fn complete_managed_play_shutdown(world: &mut acacia_ecs::World) -> Result<(), String> {
    acacia_scripting_core::managed_dispatch::reset_managed_dispatch_after_play_exit(world);
    finish_managed_play_shutdown(world)?;
    remove_managed_play_resources(world);
    Ok(())
}

fn teardown_poisoned_managed_play(world: &mut acacia_ecs::World) -> Result<usize, String> {
    run_managed_play_shutdown_sequence(
        world,
        |world| stop_native_play_services(world),
        |world| discard_managed_play_gameplay(world),
        |world| discard_managed_play_gameplay(world).map(|_| ()),
        |world| stop_native_play_services(world),
        |world| {
            acacia_scripting::ffi::script::reset_script_packet_storage(world)?;
            reset_native_play_administrative_state()
        },
        |world| invoke_managed_play_exit(world),
        |world| shutdown_managed_play_runtime(world),
        |world| complete_managed_play_shutdown(world),
    )
}
