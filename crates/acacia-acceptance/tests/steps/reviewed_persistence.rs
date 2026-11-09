use acacia_acceptance::{
    AcceptanceWorld, ReviewedPersistenceAction, ReviewedPersistenceAssertion,
    ReviewedPersistenceGiven,
};

#[cucumber::given("exact reviewed live values for level, score, health, and inventory")]
fn reviewed_live_values(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.prepare_reviewed_persistence_given(ReviewedPersistenceGiven::ReviewedLiveValues),
    );
}

#[cucumber::given("an empty scenario-owned save slot")]
fn empty_save_slot(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.prepare_reviewed_persistence_given(ReviewedPersistenceGiven::EmptySaveSlot),
    );
}

#[cucumber::when("I save the live state to that slot")]
fn save_live_state(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.execute_reviewed_persistence_when(ReviewedPersistenceAction::SaveLiveState),
    );
}

#[cucumber::then(
    "an independent ACSV artifact inspector reports the exact typed fields and container metadata"
)]
fn inspect_saved_artifact(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_persistence_then(ReviewedPersistenceAssertion::SavedArtifact),
    );
}

#[cucumber::then("the live state remains exactly unchanged")]
fn save_preserves_live_state(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world
            .record_reviewed_persistence_then(ReviewedPersistenceAssertion::SavePreservedLiveState),
    );
}

#[cucumber::given("an independently authored approved save with the reviewed typed projection")]
fn independently_authored_save(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.prepare_reviewed_persistence_given(
            ReviewedPersistenceGiven::IndependentlyAuthoredSave,
        ),
    );
}

#[cucumber::given("live state contains distinct sentinel values")]
fn sentinel_live_state(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.prepare_reviewed_persistence_given(ReviewedPersistenceGiven::SentinelLiveState),
    );
}

#[cucumber::when("I load the approved save")]
fn load_approved_save(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.execute_reviewed_persistence_when(ReviewedPersistenceAction::LoadApprovedSave),
    );
}

#[cucumber::then("the live typed state exactly matches the reviewed save projection")]
fn loaded_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_persistence_then(ReviewedPersistenceAssertion::LoadedProjection),
    );
}

#[cucumber::given("live state has a recorded typed projection")]
fn recorded_live_state(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.prepare_reviewed_persistence_given(ReviewedPersistenceGiven::RecordedLiveState),
    );
}

#[cucumber::given("the save slot contains a corrupt payload with recorded digest D")]
fn corrupt_save_slot(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.prepare_reviewed_persistence_given(ReviewedPersistenceGiven::CorruptSaveSlot),
    );
}

#[cucumber::when("I load the corrupt save slot")]
fn load_corrupt_save(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.execute_reviewed_persistence_when(ReviewedPersistenceAction::LoadCorruptSave),
    );
}

#[cucumber::then("a typed invalid-data error is returned")]
fn invalid_data_error(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_persistence_then(ReviewedPersistenceAssertion::InvalidDataError),
    );
}

#[cucumber::then("the live state exactly matches its recorded projection")]
fn failed_load_preserves_live_state(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_persistence_then(
        ReviewedPersistenceAssertion::FailedLoadPreservedLiveState,
    ));
}

#[cucumber::then("the save slot digest remains D")]
fn failed_load_preserves_slot(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_persistence_then(
            ReviewedPersistenceAssertion::FailedLoadPreservedSlot,
        ),
    );
}

#[cucumber::given(
    "the save slot contains a structurally valid maximum-schema container with recorded digest D"
)]
fn unsupported_schema_save_slot(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.prepare_reviewed_persistence_given(
            ReviewedPersistenceGiven::UnsupportedSchemaSaveSlot,
        ),
    );
}

#[cucumber::when("I load the unsupported-schema save slot")]
fn load_unsupported_schema_save(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.execute_reviewed_persistence_when(
            ReviewedPersistenceAction::LoadUnsupportedSchemaSave,
        ),
    );
}

#[cucumber::then("a typed unsupported-schema error identifies the maximum schema version")]
fn unsupported_schema_error(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world
            .record_reviewed_persistence_then(ReviewedPersistenceAssertion::UnsupportedSchemaError),
    );
}
