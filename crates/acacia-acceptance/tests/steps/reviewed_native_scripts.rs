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
