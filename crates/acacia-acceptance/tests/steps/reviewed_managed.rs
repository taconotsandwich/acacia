use acacia_acceptance::ReviewedManagedAssertion;

#[cucumber::given("the provenance-recorded real editor Acacia.Engine assembly")]
fn managed_editor_assembly(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_managed_given());
}

#[cucumber::when("managed play initializes through the CoreCLR adapter")]
fn initialize_coreclr(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_managed_when());
}

#[cucumber::then(
    "the public handshake reports exactly MANAGED_ABI_V1 with the editor capability = 65537"
)]
fn managed_abi_marker(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_managed_then(ReviewedManagedAssertion::AbiMarker),
    );
}

#[cucumber::then("the managed session reports ready")]
fn managed_session_ready(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_managed_then(ReviewedManagedAssertion::SessionReadiness),
    );
}

#[cucumber::then(
    "the resolved Acacia.Engine assembly path, length, and digest exactly match the recorded producer artifact"
)]
fn managed_assembly_identity(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_managed_then(ReviewedManagedAssertion::EngineAssemblyProvenance),
    );
}

#[cucumber::given(
    "one real managed lifecycle recorder whose script destroys itself after its second update"
)]
fn managed_lifecycle_recorder(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_managed_given());
}

#[cucumber::when("managed play runs exactly 2 fixed frames")]
fn run_managed_lifecycle(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_managed_when());
}

#[cucumber::then(
    "the lifecycle trace is exactly Awake, OnEnable, Start, Update(1), Update(2), OnDisable, OnDestroy"
)]
fn managed_lifecycle_trace(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_managed_then(ReviewedManagedAssertion::LifecycleTrace),
    );
}

#[cucumber::then("exactly 1 managed attachment is consumed")]
fn managed_attachment_count(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_managed_then(ReviewedManagedAssertion::AttachmentConsumed),
    );
}

#[cucumber::then("the managed session tears down before the fixture workspace is removed")]
fn managed_teardown_order(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_managed_then(ReviewedManagedAssertion::TeardownOrder),
    );
}

#[cucumber::given("reviewed scalar and string fields on a real managed script")]
fn managed_reviewed_fields(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_managed_given());
}

#[cucumber::when(
    "the managed script attaches through the exported transactional registration boundary"
)]
fn attach_managed_script(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_managed_when());
}

#[cucumber::then(
    "the public managed result and native world contain the exact reviewed script identity, field identities, layout, and values"
)]
fn managed_field_projection(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_managed_then(ReviewedManagedAssertion::FieldProjection),
    );
}

#[cucumber::then(
    "the wrong-layout and swapped-field-identity controls quarantine only the mismatched script while the missing-export control rejects before native mutation"
)]
fn managed_negative_controls(world: &mut acacia_acceptance::AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_managed_then(ReviewedManagedAssertion::FieldRejectionControls),
    );
}
