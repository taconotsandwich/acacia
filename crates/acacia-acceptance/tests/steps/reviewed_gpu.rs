use acacia_acceptance::{AcceptanceWorld, ReviewedGpuAssertion};
use cucumber::{given, then, when};

use super::require_reviewed_step;

#[given("four reviewed 4-by-3 solid RGBA8 source textures and an empty 8-by-6 TextureStore target")]
fn quadrant_gpu_textures(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_gpu_given());
}

#[when(
    "the GPU adapter copies the sources into four target quadrants and captures tight and 256-byte-row readbacks"
)]
fn copy_gpu_quadrants(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_gpu_when());
}

#[then("both readbacks report the exact reviewed width, height, and row layout")]
fn gpu_readback_layout(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_gpu_then(ReviewedGpuAssertion::ReadbackLayout));
}

#[then("every active RGBA8 pixel matches the independent CPU quadrant reference")]
fn gpu_pixels_match(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_gpu_then(ReviewedGpuAssertion::ActivePixels));
}

#[then(
    "the tight readback has no trailing byte and every padding byte in each padded row retains the sentinel value"
)]
fn gpu_padding_intact(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_gpu_then(ReviewedGpuAssertion::PaddingIntegrity));
}

#[given("a live 4-by-3 TextureStore target cleared red with recorded tight and padded readbacks")]
fn recorded_gpu_target(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.prepare_reviewed_gpu_given());
}

#[when(
    "I release its handle, allocate a distinct 7-by-2 target, clear it blue, and capture tight and padded readbacks"
)]
fn replace_gpu_target(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.execute_reviewed_gpu_when());
}

#[then("the released handle remains invalid and the replacement handle has a distinct identity")]
fn replacement_gpu_identity(world: &mut AcceptanceWorld) {
    require_reviewed_step(
        world.record_reviewed_gpu_then(ReviewedGpuAssertion::ReplacementIdentity),
    );
}

#[then("the replacement readbacks contain exactly 7 by 2 blue pixels")]
fn replacement_gpu_pixels(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_gpu_then(ReviewedGpuAssertion::ReplacementPixels));
}

#[then(
    "no old row, red pixel, or tight tail is observed, and every padding byte retains the staging sentinel"
)]
fn no_stale_gpu_bytes(world: &mut AcceptanceWorld) {
    require_reviewed_step(world.record_reviewed_gpu_then(ReviewedGpuAssertion::NoStaleBytes));
}
