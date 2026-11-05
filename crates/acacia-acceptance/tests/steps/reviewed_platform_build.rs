use acacia_acceptance::{
    AcceptanceWorld, ReviewedPlatformBuildAssertion as PlatformBuildAssertion,
};
use cucumber::{given, then, when};

use super::require_reviewed_step;

#[given("all retained producer artifacts come from the same Android arm64 release build")]
fn retained_android_producers(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_platform_build());
}

#[when("the platform-build adapter builds and bundles the isolated Android project")]
fn build_android_bundle(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_platform_build());
}

#[then("the Gradle project has the required settings, manifest entries, sources, and assets")]
fn required_gradle_project(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_platform_build(PlatformBuildAssertion::AndroidProject),
    );
}

#[then("arm64-v8a/libacacia_runtime.so is the independently inspected AArch64 producer artifact")]
fn android_native_artifact(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_platform_build(PlatformBuildAssertion::AndroidRuntime),
    );
}

#[then(
    "every producer-derived staged runtime, data, and script file exactly matches its retained producer artifact"
)]
fn android_staged_producers(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_platform_build(PlatformBuildAssertion::AndroidStaging),
    );
}

#[given("an isolated Web project with the reviewed public sentinel and no managed scripts")]
fn isolated_web_project(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_platform_build());
}

#[when("the platform-build adapter builds and bundles its Web release")]
fn build_web_bundle(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_platform_build());
}

#[then("the real WebAssembly artifact exports the function acacia_runtime_run_web")]
fn webassembly_export(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_platform_build(PlatformBuildAssertion::WebAssemblyExport),
    );
}

#[then(
    "the generated JavaScript directly exports a function whose body contains a call to that exact WebAssembly member"
)]
fn javascript_export(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_platform_build(PlatformBuildAssertion::JavaScriptRuntimeCall),
    );
}

#[then(
    "index.html, main.js, asset-manifest.json, data files, file references, and digests match the reviewed producer projection"
)]
fn web_bundle_projection(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_platform_build(PlatformBuildAssertion::WebBundle));
}

#[then("no managed boot script is present")]
fn no_managed_boot_script(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_platform_build(PlatformBuildAssertion::ManagedBootScripts),
    );
}
