#[cucumber::given("one mapped server and client entity with an exact Health component")]
fn mapped_health_entities(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_loopback_replication());
}

#[cucumber::when("the server changes Health and I pump exactly 1 deterministic loopback tick")]
fn pump_health_delta(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_loopback_replication());
}

#[cucumber::then("the client retains exactly 1 entity mapping")]
fn client_mapping(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_loopback_replication(acacia_acceptance::ReviewedLoopbackAssertion::EntityMapping),
    );
}

#[cucumber::then("the client contains the exact changed Health component")]
fn client_health(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_loopback_replication(acacia_acceptance::ReviewedLoopbackAssertion::Health),
    );
}

#[cucumber::then("no unrelated applied message is observed")]
fn unrelated_messages(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_loopback_replication(
            acacia_acceptance::ReviewedLoopbackAssertion::UnrelatedAppliedMessages,
        ),
    );
}
