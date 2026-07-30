use acacia_acceptance::{AcceptanceWorld, ReviewedImportAssertion};

#[cucumber::given("a textured glTF with reviewed geometry, image, and dependency bytes")]
fn textured_gltf(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_supported_import());
}

#[cucumber::when("I import it through the real worker process")]
fn import_through_worker(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_supported_import());
}

#[cucumber::then(
    "source and staged dependency paths and digests exactly match the hand-authored projection"
)]
fn imported_paths_and_digests(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::SupportedDependencies),
    );
}

#[cucumber::then(
    "hierarchy, mesh fields, material binding, and texture key exactly match the hand-authored projection"
)]
fn imported_mesh_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::SupportedScene),
    );
}

#[cucumber::then(
    "the registry dependency graph and every published object digest exactly match the hand-authored projection"
)]
fn imported_registry_projection(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::SupportedRegistry),
    );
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

#[cucumber::then(
    "no registry, manifest, object, imported source, dependency, or staging publication is created"
)]
fn no_import_publication(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::RejectedPublication),
    );
}

#[cucumber::given("terrain is current after import with tile_world_size 1")]
fn current_terrain_import(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_changed_terrain());
}

#[cucumber::when("I change tile_world_size to 8 and run reimport through the worker process")]
fn change_terrain_settings(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_changed_terrain());
}

#[cucumber::then("the source asset ID remains unchanged")]
fn terrain_asset_identity(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::ChangedTerrainIdentity),
    );
}

#[cucumber::then("the decoded terrain output reports tile_world_size 8")]
fn terrain_output_setting(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::ChangedTerrainSetting),
    );
}

#[cucumber::then("the action digest and object digest both change")]
fn terrain_digests_change(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::ChangedTerrainDigests),
    );
}

#[cucumber::then("the asset is absent from the stale set after publication")]
fn terrain_not_stale(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::ChangedTerrainStaleSet),
    );
}

#[cucumber::given(
    "a current terrain import with recorded generation SHA, project-import HEAD bytes, artifact projection, and empty stale set"
)]
fn recorded_terrain_publication(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_noop_terrain());
}

#[cucumber::when("I run reimport without changing source, settings, target, or importer")]
fn unchanged_terrain_reimport(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_noop_terrain());
}

#[cucumber::then("the product import result is Skipped")]
fn skipped_terrain_reimport(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::NoopResult),
    );
}

#[cucumber::then("the generation SHA and project-import HEAD bytes remain exactly unchanged")]
fn terrain_generation_unchanged(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::NoopGeneration),
    );
}

#[cucumber::then("the changed asset ID set is empty")]
fn no_changed_asset(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::NoopChangedAssets),
    );
}

#[cucumber::then(
    "every artifact identity, dependency, and object digest remains exactly unchanged"
)]
fn terrain_artifacts_unchanged(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::NoopArtifacts),
    );
}

#[cucumber::then("the stale set remains empty")]
fn stale_set_empty(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_import(ReviewedImportAssertion::NoopStaleSet),
    );
}
