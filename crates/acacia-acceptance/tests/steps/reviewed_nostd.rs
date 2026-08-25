use acacia_acceptance::{AcceptanceWorld, ReviewedNostdAssertion};
use cucumber::{given, then, when};

use super::require_reviewed_step;

#[given("an isolated project from the nostd-minimal template")]
fn isolated_nostd_project(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_nostd());
}

#[given("the same project with acacia-platform-build and acacia-platform-bare enabled")]
fn isolated_bare_project(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_nostd());
}

#[when("the build CLI builds its release with the manifest-default host profile")]
fn build_nostd_desktop(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_nostd());
}

#[when("the build CLI builds --target bare")]
fn build_nostd_bare(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_nostd());
}

#[then("the linked tree is exactly the acacia-runtime executable and data/content.image")]
fn desktop_linked_tree(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_nostd(ReviewedNostdAssertion::DesktopTree));
}

#[then("the executable run with --ticks 60 exits 0")]
fn desktop_clean_exit(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_nostd(ReviewedNostdAssertion::DesktopExit));
}

#[then("the generated host graph contains no acacia-runtime std crate")]
fn desktop_host_graph(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_nostd(ReviewedNostdAssertion::DesktopGraph));
}

#[then(
    "the linked tree is exactly libacacia_host.a, acacia_host.h, acacia-runtime-linkcheck, and data/content.image"
)]
fn bare_linked_tree(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_nostd(ReviewedNostdAssertion::BareTree));
}

#[then(
    "llvm-nm on the staticlib shows acacia_host_init, acacia_host_tick, acacia_host_shutdown, acacia_host_exit_code, and _acacia_scripts"
)]
fn bare_exports(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_nostd(ReviewedNostdAssertion::BareExports));
}
