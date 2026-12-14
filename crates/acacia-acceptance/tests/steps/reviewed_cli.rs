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
    crate::steps::require_reviewed_step(world.record_reviewed_build_rejection(&error_class, &error_message));
}

#[cucumber::then("the project inventory and output location remain byte-for-byte unchanged")]
fn record_build_inventories(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_cli(ReviewedCliAssertion::InvalidInventories));
}

#[cucumber::then("no artifact, manifest, lockfile, or partial staging tree is published")]
fn record_build_publication(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.record_reviewed_cli(ReviewedCliAssertion::InvalidPublication));
}

#[cucumber::given("an isolated project declaring the reviewed host profiles")]
fn isolated_host_build_project(world: &mut AcceptanceWorld) {
    crate::steps::require_reviewed_step(world.prepare_reviewed_cli());
}

#[cucumber::when(regex = r"^the build CLI is invoked with (.+) after applying ([a-z-]+)$")]
fn reject_invalid_host_build(world: &mut AcceptanceWorld, flags: String, manifest_tweak: String) {
    crate::steps::require_reviewed_step(world.execute_reviewed_invalid_host_build(&flags, &manifest_tweak));
}

#[cucumber::then(regex = r"^the typed host rejection has exact message (.+)$")]
fn record_host_build_rejection(world: &mut AcceptanceWorld, error_message: String) {
    let error_message = error_message.replace("&lt;", "<").replace("&gt;", ">");
    crate::steps::require_reviewed_step(world.record_reviewed_host_rejection(&error_message));
}
