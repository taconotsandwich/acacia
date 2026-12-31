mod access;
mod clock;
mod input;
mod lifecycle;
mod operations;
mod query;
mod snapshot;
mod tasks;
mod wire;

pub(crate) use access::remove_owner_instances;
pub use clock::{acacia_behavior_configure_clock, acacia_behavior_post_feedback, acacia_behavior_step};
pub use lifecycle::{acacia_behavior_create, acacia_behavior_destroy};
pub use operations::{
    acacia_behavior_bind_target, acacia_behavior_cancel, acacia_behavior_continue_event, acacia_behavior_force_state,
    acacia_behavior_reset, acacia_behavior_resume_action, acacia_behavior_resume_condition,
    acacia_behavior_resume_task, acacia_behavior_set_paused, acacia_behavior_stop, acacia_behavior_swap,
    acacia_behavior_tick,
};
pub use query::acacia_behavior_get_state;
pub use snapshot::{acacia_behavior_snapshot_copy, acacia_behavior_snapshot_len};

pub fn register() {
    struct Behavior;
    acacia_scripting_core::script_teardown::register_detach_hook::<Behavior>(
        |world, entity, script_type_id, attachment_identity| {
            remove_owner_instances(
                world,
                acacia_behavior::BehaviorOwner::new(entity, script_type_id.value(), attachment_identity),
            );
        },
    );
    acacia_scripting_core::requested_assets::register::<Behavior>(&[
        <acacia_behavior::BehaviorGraph as acacia_core::Asset>::TYPE_NAME,
    ]);
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-behavior-ffi",
    exports: [
        acacia_behavior_configure_clock,
        acacia_behavior_post_feedback,
        acacia_behavior_step,
        acacia_behavior_create,
        acacia_behavior_destroy,
        acacia_behavior_bind_target,
        acacia_behavior_cancel,
        acacia_behavior_continue_event,
        acacia_behavior_force_state,
        acacia_behavior_reset,
        acacia_behavior_resume_action,
        acacia_behavior_resume_condition,
        acacia_behavior_resume_task,
        acacia_behavior_set_paused,
        acacia_behavior_stop,
        acacia_behavior_swap,
        acacia_behavior_tick,
        acacia_behavior_get_state,
        acacia_behavior_snapshot_copy,
        acacia_behavior_snapshot_len,
    ],
}

#[cfg(test)]
#[path = "tests/behavior/mod.rs"]
mod tests;

pub mod ffi_types {
    include!("ffi_types_behavior.rs");
}
