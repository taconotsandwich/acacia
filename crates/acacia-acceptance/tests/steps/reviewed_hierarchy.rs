use acacia_acceptance::{AcceptanceWorld, ReviewedHierarchyAssertion};

#[cucumber::given("the real hierarchy UI shows World as a root and Camera as its child")]
fn world_and_camera(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_multiple_root_hierarchy());
}

#[cucumber::when("I drag Camera before World through the real hierarchy callback")]
fn promote_camera(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_multiple_root_hierarchy());
}

#[cucumber::then("Camera and World are two valid ordered roots in that order")]
fn ordered_roots(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_hierarchy(ReviewedHierarchyAssertion::OrderedRoots),
    );
}

#[cucumber::then("the original World subtree remains intact")]
fn world_subtree(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_hierarchy(ReviewedHierarchyAssertion::WorldSubtree),
    );
}

#[cucumber::then("Camera is selected")]
fn camera_selected(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_hierarchy(ReviewedHierarchyAssertion::CameraSelection),
    );
}

#[cucumber::given("independent 2D Sprite and 3D World roots in the real hierarchy UI")]
fn mixed_dimension_roots(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_invalid_dimension_hierarchy());
}

#[cucumber::when("I drag Sprite inside World through the real hierarchy callback")]
fn reject_mixed_dimension_drop(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_invalid_dimension_hierarchy());
}

#[cucumber::then("a typed dimension-validation error is returned")]
fn dimension_error(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_hierarchy(ReviewedHierarchyAssertion::DimensionError),
    );
}

#[cucumber::then("hierarchy, selection, undo, redo, and world state remain exactly unchanged")]
fn unchanged_state(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_hierarchy(ReviewedHierarchyAssertion::RejectedState),
    );
}

#[cucumber::then("the reviewed public UI diagnostic is presented")]
fn public_diagnostic(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_hierarchy(ReviewedHierarchyAssertion::PublicDiagnostic),
    );
}
