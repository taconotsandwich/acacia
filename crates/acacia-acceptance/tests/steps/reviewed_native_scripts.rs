#[cucumber::given("one real native script whose second update despawns its entity")]
fn native_self_destroy_script(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_native_script_given());
}

#[cucumber::when("the fixture runs exactly 2 fixed frames through the runtime-play adapter")]
fn run_native_lifecycle(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_native_script_when());
}

#[cucumber::then("the native trace is exactly Attach, Update(1), Update(2), Destroy")]
fn native_lifecycle_trace(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_native_script_then(acacia_acceptance::ReviewedNativeScriptAssertion::LifecycleTrace),
    );
}

#[cucumber::then("the scripted entity is absent")]
fn native_entity_absent(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world
            .record_reviewed_native_script_then(acacia_acceptance::ReviewedNativeScriptAssertion::ScriptedEntityAbsent),
    );
}

#[cucumber::then("no native script failure is observed")]
fn no_native_failure(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_native_script_then(
            acacia_acceptance::ReviewedNativeScriptAssertion::NoNativeScriptFailure,
        ),
    );
}

#[cucumber::given("native attachment returns ColumnNotRegistered on its first attempt")]
fn first_attachment_failure(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_native_script_given());
}

#[cucumber::given("the required column becomes registered before the next frame")]
fn register_required_column(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_native_script_given());
}

#[cucumber::when("the fixture runs exactly 2 fixed frames")]
fn run_attachment_retry(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_native_script_when());
}

#[cucumber::then("exactly 1 typed attachment failure is reported")]
fn typed_attachment_failure(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_native_script_then(acacia_acceptance::ReviewedNativeScriptAssertion::AttachmentFailure),
    );
}

#[cucumber::then("the second attempt attaches exactly 1 native script instance")]
fn native_retry_attachment(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_native_script_then(acacia_acceptance::ReviewedNativeScriptAssertion::AttachedInstance),
    );
}

#[cucumber::then("that instance receives exactly 1 update")]
fn native_retry_update(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_native_script_then(
            acacia_acceptance::ReviewedNativeScriptAssertion::AttachedInstanceUpdate,
        ),
    );
}

#[cucumber::then("pending attachment state is consumed only after the successful attachment")]
fn attachment_state_consumption(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_native_script_then(
            acacia_acceptance::ReviewedNativeScriptAssertion::PendingStateTransition,
        ),
    );
}
