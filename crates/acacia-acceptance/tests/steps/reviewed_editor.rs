use acacia_acceptance::{AcceptanceWorld, ReviewedEditorAssertion};

#[cucumber::given(
    "the reviewed Unix editor project and its initial model, selection, dirty-state, and history projection"
)]
fn initial_editor_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_editor_authoring());
}

#[cucumber::when(regex = r"^I perform exactly one editor-session action: (.+)$")]
fn perform_editor_action(world: &mut AcceptanceWorld, action: String) {
    crate::steps::require_reviewed_step(world.execute_reviewed_editor_action(&action));
}

#[cucumber::then(
    regex = r"^the model, selection, dirty state, and history exactly match the reviewed (.+) projection$"
)]
fn editor_action_projection(world: &mut AcceptanceWorld, projection: String) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor_action_projection(&projection),
    );
}

#[cucumber::given("the reviewed Camera-to-History-Camera rename transaction has completed")]
fn completed_rename_transaction(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_editor_history());
}

#[cucumber::when("I undo and then redo that transaction")]
fn undo_and_redo_transaction(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_editor_history());
}

#[cucumber::then(
    "the recorded transition trace returns to the exact initial projection and then the exact renamed projection"
)]
fn undo_redo_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::HistoryTrace),
    );
}

#[cucumber::then("undo and redo report the same nonempty transaction identity")]
fn transaction_identity(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::HistoryIdentity),
    );
}

#[cucumber::given("the reviewed editor project has Camera renamed to Main Camera and is dirty")]
fn dirty_renamed_editor_project(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_editor_save());
}

#[cucumber::when("I save the world and reopen the project through the editor-session adapter")]
fn save_and_reopen_editor_project(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_editor_save());
}

#[cucumber::then("the saved world bytes exactly match the independently reviewed canonical bytes")]
fn canonical_saved_world(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::SavedBytes),
    );
}

#[cucumber::then(
    "the reopened semantic projection exactly matches the reviewed Main Camera projection"
)]
fn reopened_editor_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::ReopenedProjection),
    );
}

#[cucumber::then("the reopened dirty state is clear")]
fn reopened_editor_clean(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::ReopenedClean),
    );
}

#[cucumber::given("two identical copies of the reviewed Unix editor project")]
fn two_editor_project_copies(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_editor_parity());
}

#[cucumber::given(
    "the reviewed request sequence selects Camera, renames it to Main Camera, and enables the disabled root"
)]
fn editor_request_sequence(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_editor_request_sequence());
}

#[cucumber::when(
    "I run the sequence once through direct editor control and once through one long-lived NDJSON child process"
)]
fn direct_and_ndjson_routes(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_editor_parity());
}

#[cucumber::then("every response from each route exactly matches the reviewed response sequence")]
fn editor_response_sequence(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::RouteResponses),
    );
}

#[cucumber::then("each final project projection exactly matches the reviewed edited projection")]
fn final_editor_projections(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::RouteProjections),
    );
}

#[cucumber::then("the two response sequences and final projections exactly match each other")]
fn editor_routes_match(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::RouteParity),
    );
}

#[cucumber::given("the reviewed world, selection, undo, redo, dirty-state, and disk projections")]
fn editor_rollback_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_editor_rollback());
}

#[cucumber::when(
    "I send a rename request for Camera without the required name through the NDJSON process"
)]
fn malformed_ndjson_rename(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_editor_malformed_request());
}

#[cucumber::then("the response is InvalidArguments and names the missing name argument")]
fn invalid_arguments_response(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::MalformedResponse),
    );
}

#[cucumber::then(
    "the world, selection, undo, redo, dirty-state, and disk projections remain exactly unchanged"
)]
fn malformed_editor_state_unchanged(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_editor(ReviewedEditorAssertion::MalformedUnchanged),
    );
}
