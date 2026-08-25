use acacia_acceptance::{AcceptanceWorld, ReviewedCliAssertion};

#[cucumber::given("an isolated project and an empty output location")]
fn isolated_build_project(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_cli());
}

#[cucumber::when(regex = r"^the build CLI receives target ([^ ]+) and profile ([^ ]+)$")]
fn reject_invalid_build(world: &mut AcceptanceWorld, target: String, profile: String) {
    crate::steps::require_reviewed_step(world.execute_reviewed_invalid_build(&target, &profile));
}

#[cucumber::then(regex = r"^the typed build rejection is ([a-z-]+) with exact message (.+)$")]
fn record_build_rejection(world: &mut AcceptanceWorld, error_class: String, error_message: String) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_build_rejection(&error_class, &error_message),
    );
}

#[cucumber::then("the project inventory and output location remain byte-for-byte unchanged")]
fn record_build_inventories(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_cli(ReviewedCliAssertion::InvalidInventories),
    );
}

#[cucumber::then("no artifact, manifest, lockfile, or partial staging tree is published")]
fn record_build_publication(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_cli(ReviewedCliAssertion::InvalidPublication),
    );
}

#[cucumber::given("an isolated project declaring the reviewed host profiles")]
fn isolated_host_build_project(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_cli());
}

#[cucumber::when(regex = r"^the build CLI is invoked with (.+) after applying ([a-z-]+)$")]
fn reject_invalid_host_build(world: &mut AcceptanceWorld, flags: String, manifest_tweak: String) {
    crate::steps::require_reviewed_step(
        world.execute_reviewed_invalid_host_build(&flags, &manifest_tweak),
    );
}

#[cucumber::then(regex = r"^the typed host rejection has exact message (.+)$")]
fn record_host_build_rejection(world: &mut AcceptanceWorld, error_message: String) {
    let error_message = error_message.replace("&lt;", "<").replace("&gt;", ">");
    crate::steps::require_reviewed_step(world.record_reviewed_host_rejection(&error_message));
}

#[cucumber::given(
    "an immutable local registry where c11-alpha and c11-beta depend on compatible c11-shared releases"
)]
fn immutable_diamond_registry(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_cli());
}

#[cucumber::when("the package CLI resolves, locks, caches, and checks out the diamond")]
fn resolve_package_diamond(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_package());
}

#[cucumber::then(
    "the graph and canonical lockfile contain exactly 1 reviewed highest-compatible c11-shared entry"
)]
fn record_shared_release(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_cli(ReviewedCliAssertion::DiamondSharedRelease),
    );
}

#[cucumber::then(
    "every source identity, version, tag, commit, and dependency edge matches the reviewed graph"
)]
fn record_package_graph(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_cli(ReviewedCliAssertion::DiamondGraph),
    );
}

#[cucumber::then(
    "every owned cache and read-only checkout matches the reviewed files and commit identity"
)]
fn record_package_storage(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_cli(ReviewedCliAssertion::DiamondStorage),
    );
}

#[cucumber::given("local packages c11-cycle-a and c11-cycle-b form the directed cycle A to B to A")]
fn cyclic_local_packages(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_cli());
}

#[cucumber::when("the package resolver resolves the cycle through the package CLI boundary")]
fn resolve_package_cycle(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.execute_reviewed_package());
}

#[cucumber::then(
    "a typed circular-dependency error names exactly c11-cycle-a, c11-cycle-b, c11-cycle-a"
)]
fn record_package_cycle(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_cli(ReviewedCliAssertion::CycleError),
    );
}

#[cucumber::then("no lockfile, cache, checkout, or build artifact is created")]
fn record_cycle_publication(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_cli(ReviewedCliAssertion::CyclePublication),
    );
}

#[cucumber::then("the project and immutable registry inventories remain byte-for-byte unchanged")]
fn record_cycle_inventories(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(
        world.record_reviewed_cli(ReviewedCliAssertion::CycleInventories),
    );
}
