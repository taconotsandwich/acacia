use acacia_acceptance::{AcceptanceWorld, ReviewedManagedSdkAssertion};
use cucumber::{given, then, when};

use super::require_reviewed_step;

#[given("the local fixture directory managed_sdk")]
fn managed_sdk_fixture(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_managed_sdk());
}

#[given("an empty scenario-owned Acacia SDK cache")]
fn empty_managed_sdk_cache(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.require_empty_managed_sdk_cache());
}

#[given("the managed SDK distribution is unavailable")]
fn unavailable_managed_sdk_distribution(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.make_managed_sdk_distribution_unavailable());
}

#[when("the retained Acacia CLI scaffolds the reviewed C# package")]
fn scaffold_csharp_package(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_managed_sdk_package_pin());
}

#[when(
    "the retained Acacia CLI scaffolds an asset-free Rust-only project and reaches the managed-source absence boundary"
)]
fn rust_project_reaches_managed_boundary(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_rust_inert_managed_sdk_build());
}

#[then("the package global.json selects SDK 10.0.403 with rollForward disable")]
fn exact_package_sdk_pin(world: &mut AcceptanceWorld) {
    record(world, ReviewedManagedSdkAssertion::PackagePin);
}

#[then(regex = r"^the managed SDK distribution received exactly ([0-9]+) requests$")]
fn distribution_requests(world: &mut AcceptanceWorld, expected: String) {
    record(
        world,
        ReviewedManagedSdkAssertion::DistributionRequests(parse_count(&expected)),
    );
}

#[then(regex = r"^the Acacia SDK cache contains exactly ([0-9]+) published installations$")]
fn published_installations(world: &mut AcceptanceWorld, expected: String) {
    record(
        world,
        ReviewedManagedSdkAssertion::PublishedInstallations(parse_count(&expected)),
    );
}

#[then("the Rust-only project has no managed SDK pin")]
fn rust_project_has_no_sdk_pin(world: &mut AcceptanceWorld) {
    record(world, ReviewedManagedSdkAssertion::RustNoPin);
}

fn record(world: &mut AcceptanceWorld, assertion: ReviewedManagedSdkAssertion) {
    require_reviewed_step(world.record_reviewed_managed_sdk(assertion));
}

fn parse_count(value: &str) -> u64 {
    value
        .parse()
        .unwrap_or_else(|error| panic!("reviewed managed SDK count `{value}` is invalid: {error}"))
}
