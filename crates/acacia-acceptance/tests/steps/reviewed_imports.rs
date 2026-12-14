use acacia_acceptance::{AcceptanceWorld, ReviewedImportAssertion};

#[cucumber::given("a textured glTF with reviewed geometry, image, and dependency bytes")]
fn textured_gltf(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_supported_import());
}

#[cucumber::when("I import it through the real worker process")]
fn import_through_worker(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_supported_import());
}

#[cucumber::then("source and staged dependency paths and digests exactly match the hand-authored projection")]
fn imported_paths_and_digests(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_import(ReviewedImportAssertion::SupportedDependencies));
}

#[cucumber::then(
    "hierarchy, mesh fields, material binding, and texture key exactly match the hand-authored projection"
)]
fn imported_mesh_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_import(ReviewedImportAssertion::SupportedScene));
}

#[cucumber::then(
    "the registry dependency graph and every published object digest exactly match the hand-authored projection"
)]
fn imported_registry_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_import(ReviewedImportAssertion::SupportedRegistry));
}

#[cucumber::given(regex = r"^an isolated Unix editor project and the reviewed (.+) model input$")]
fn rejected_model_input(world: &mut AcceptanceWorld, input: String) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_rejected_import(&input));
}

#[cucumber::when("I submit the input through the real import worker process")]
fn submit_import_worker_input(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_rejected_import());
}

#[cucumber::then(regex = r"^the typed import failure has phase ([^ ]+) and kind ([^ ]+)$")]
fn typed_import_failure(world: &mut AcceptanceWorld, phase: String, kind: String) {
    crate::steps::require_reviewed_step(world.record_reviewed_rejected_failure(&phase, &kind));
}

#[cucumber::then(regex = r"^its source context exactly matches (.+)$")]
fn rejected_source_context(world: &mut AcceptanceWorld, context: String) {
    crate::steps::require_reviewed_step(world.record_reviewed_rejected_context(&context));
}

#[cucumber::then("no registry, manifest, object, imported source, dependency, or staging publication is created")]
fn no_import_publication(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_import(ReviewedImportAssertion::RejectedPublication));
}
