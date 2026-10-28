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

#[given("a poison dotnet is first on the retained CLI PATH")]
fn poison_dotnet_path(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.enable_managed_sdk_poison_path());
}

#[given(regex = r"^the reviewed host SDK archive reports version ([0-9]+\.[0-9]+\.[0-9]+)$")]
fn valid_managed_sdk_archive(world: &mut AcceptanceWorld, version: String) {
    require_reviewed_step(world.configure_valid_managed_sdk_archive(&version));
}

#[given(regex = r"^the reviewed host SDK archive has (.+)$")]
fn rejected_managed_sdk_archive(world: &mut AcceptanceWorld, mutation: String) {
    require_reviewed_step(world.configure_reviewed_managed_sdk_archive(&mutation));
}

#[given("the managed SDK distribution is unavailable")]
fn unavailable_managed_sdk_distribution(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.make_managed_sdk_distribution_unavailable());
}

#[when("the retained Acacia CLI scaffolds the reviewed C# package")]
fn scaffold_csharp_package(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_managed_sdk_package_pin());
}

#[when("the retained Acacia CLI builds the reviewed managed fixture project")]
fn first_managed_compilation(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_first_managed_sdk_build());
}

#[when("the managed SDK distribution goes offline")]
fn managed_sdk_distribution_goes_offline(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.make_managed_sdk_distribution_unavailable());
}

#[when("the retained Acacia CLI builds the reviewed managed fixture project again")]
fn second_managed_compilation(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_second_managed_sdk_build());
}

#[when("the retained Acacia CLI builds the reviewed untrusted managed fixture project")]
fn rejected_managed_compilation(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_rejected_managed_sdk_build());
}

#[when(
    "the retained Acacia CLI scaffolds an asset-free Rust-only project and reaches the managed-source absence boundary"
)]
fn rust_project_reaches_managed_boundary(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_rust_inert_managed_sdk_build());
}

#[then("the package global.json selects SDK 10.0.402 with rollForward disable")]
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

#[then("the reviewed SDK archive was requested exactly once")]
fn archive_requested_once(world: &mut AcceptanceWorld) {
    record(world, ReviewedManagedSdkAssertion::ArchiveRequestedOnce);
}

#[then("one complete SDK installation is published in the Acacia cache")]
fn one_complete_installation(world: &mut AcceptanceWorld) {
    record(
        world,
        ReviewedManagedSdkAssertion::PublishedInstallations(1),
    );
}

#[then("every managed host invocation uses the same canonical cached executable")]
fn canonical_cached_executable(world: &mut AcceptanceWorld) {
    record(world, ReviewedManagedSdkAssertion::CanonicalExecutable);
}

#[then("every managed host invocation has DOTNET_ROOT set to the cached SDK root")]
fn exact_dotnet_root(world: &mut AcceptanceWorld) {
    record(world, ReviewedManagedSdkAssertion::ExactDotnetRoot);
}

#[then(regex = r"^the poison dotnet was invoked exactly ([0-9]+) times$")]
fn poison_invocations(world: &mut AcceptanceWorld, expected: String) {
    record(
        world,
        ReviewedManagedSdkAssertion::PoisonInvocations(parse_count(&expected)),
    );
}

#[then(regex = r"^managed SDK provisioning rejects it as ([a-z-]+)$")]
fn managed_sdk_rejection(world: &mut AcceptanceWorld, class: String) {
    record(world, ReviewedManagedSdkAssertion::Rejection(class));
}

#[then(regex = r"^the fixture escape path contains exactly ([0-9]+) entries$")]
fn fixture_escape_entries(world: &mut AcceptanceWorld, expected: String) {
    record(
        world,
        ReviewedManagedSdkAssertion::EscapeEntries(parse_count(&expected)),
    );
}

#[then(regex = r"^the SDK cache contains exactly ([0-9]+) partial staging artifacts$")]
fn partial_staging_artifacts(world: &mut AcceptanceWorld, expected: String) {
    record(
        world,
        ReviewedManagedSdkAssertion::PartialStagingArtifacts(parse_count(&expected)),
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
