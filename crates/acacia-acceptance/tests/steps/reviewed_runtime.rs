#[cucumber::given("the falling_body fixture and its reviewed frame-zero authored projection")]
fn frame_partition_fixture(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_runtime_given());
}

#[cucumber::when(
    "one fresh session runs 60 fixed frames and another fresh session runs 30 then 30 fixed frames"
)]
fn run_frame_partitions(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_runtime_when());
}

#[cucumber::then("the two frame-60 canonical public node projections are bit-identical")]
fn frame_partition_projection(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::FramePartitionProjection,
    ));
}

#[cucumber::then("both frame-60 projections differ from the frame-zero authored transform")]
fn frame_partition_non_vacuous(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::FramePartitionNonVacuous,
    ));
}

#[cucumber::given("a reviewed free dynamic body with zero gravity and no authored motion source")]
fn zero_gravity_body(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_runtime_given());
}

#[cucumber::given("its reviewed authored position, rotation, and scale")]
fn zero_gravity_authored_transform(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_runtime_given());
}

#[cucumber::when("I run the body for 60 fixed frames through the runtime-play adapter")]
fn run_zero_gravity_body(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_runtime_when());
}

#[cucumber::then("its position, rotation, and scale remain bit-identical to their authored values")]
fn zero_gravity_projection(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::ZeroGravityTransform,
    ));
}

#[cucumber::given("the shared sample project sample-core")]
fn shared_core_sample(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_runtime_given());
}

#[cucumber::given(
    "the reviewed core projection for this fixture contains world main with exactly the root node Root"
)]
fn reviewed_core_projection(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_runtime_given());
}

#[cucumber::when("I run the project for 5 fixed frames through the runtime-play adapter")]
fn run_core_sample(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_runtime_when());
}

#[cucumber::then(
    "the observed world and root-node projection exactly matches the reviewed core projection"
)]
fn core_sample_projection(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::SmokeProjection,
    ));
}

#[cucumber::then("the fixture source digest remains unchanged")]
fn core_fixture_identity(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::FixtureUnchanged,
    ));
}

#[cucumber::given("the reviewed authored FallingBody projection")]
fn reviewed_falling_body(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_runtime_given());
}

#[cucumber::given("an active play session has advanced 60 fixed frames")]
fn advanced_play_session(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_runtime_given());
}

#[cucumber::when("I exit play mode and enter a fresh play session")]
fn reenter_play_mode(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_runtime_when());
}

#[cucumber::then("the fresh session begins at frame 0")]
fn fresh_session_frame(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_runtime_then(acacia_acceptance::ReviewedRuntimeAssertion::ResetFrame),
    );
}

#[cucumber::then(
    "its public node projection exactly matches the reviewed authored FallingBody projection"
)]
fn fresh_session_projection(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::ResetProjection,
    ));
}

#[cucumber::then("the prior session's changed frame-60 FallingBody position projection is absent")]
fn prior_session_absent(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::ResetPriorAbsent,
    ));
}

#[cucumber::given(
    "the runtime_lifecycle fixture and its reviewed authored and frame-three projections"
)]
fn runtime_lifecycle_fixture(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_runtime_given());
}

#[cucumber::when(
    "I execute one enter, three-fixed-frame, and exit lifecycle through the runtime-play adapter"
)]
fn run_complete_lifecycle(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_runtime_when());
}

#[cucumber::then(
    "the public state sequence is inactive, active at frame 0, active at frame 3, and inactive"
)]
fn runtime_state_sequence(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::LifecycleSequence,
    ));
}

#[cucumber::then("the frame-three projection exactly matches the reviewed frame-three projection")]
fn runtime_frame_three_projection(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::LifecycleFrameThree,
    ));
}

#[cucumber::then("the authored fixture bytes remain unchanged")]
fn runtime_fixture_unchanged(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_runtime_then(
        acacia_acceptance::ReviewedRuntimeAssertion::FixtureUnchanged,
    ));
}
