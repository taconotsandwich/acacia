use acacia_acceptance::{
    AcceptanceWorld, PlatformTarget, ReviewedPlatformRuntimeAssertion as PlatformRuntimeAssertion,
};
use cucumber::{given, then, when};

use super::require_reviewed_step;

#[given("the packaged Windows runtime fixture contains the reviewed semantic probe")]
fn windows_runtime_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_platform_runtime(PlatformTarget::Windows));
}

#[when("it launches on an actual Windows target and runs exactly 3 controlled frames")]
fn launch_windows_runtime(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_platform_runtime(PlatformTarget::Windows));
}

#[given("the packaged iOS runtime fixture contains the reviewed semantic probe")]
fn ios_runtime_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_platform_runtime(PlatformTarget::Ios));
}

#[when("it launches on an actual iOS target and runs exactly 3 controlled frames")]
fn launch_ios_runtime(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_platform_runtime(PlatformTarget::Ios));
}

#[given("the packaged Android runtime fixture contains the reviewed semantic probe")]
fn android_runtime_probe(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_platform_runtime(PlatformTarget::Android));
}

#[when("it launches on an actual Android target and runs exactly 3 controlled frames")]
fn launch_android_runtime(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_platform_runtime(PlatformTarget::Android));
}

#[then("the target probe emits the exact reviewed frame and world projection")]
fn target_probe_projection(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_platform_runtime(PlatformRuntimeAssertion::ProbeProjection),
    );
}

#[then(
    "the launched package and executable identities exactly match their retained producer artifacts"
)]
fn launched_producer_identities(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_platform_runtime(PlatformRuntimeAssertion::ProducerArtifacts),
    );
}

#[then(
    "the execution target and device identity exactly match the retained target-device capability lease"
)]
fn target_device_lease(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_platform_runtime(PlatformRuntimeAssertion::TargetDevice),
    );
}
