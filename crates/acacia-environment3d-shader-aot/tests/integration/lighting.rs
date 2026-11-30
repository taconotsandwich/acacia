//! Lighting on the GPU: direct light on surfaces and the indirect lighting
//! data.

mod direct;
#[path = "../../../acacia-shader-test-support/src/fixtures/lighting.rs"]
pub(crate) mod fixture;
mod indirect;
#[path = "../../../acacia-shader-test-support/src/fixtures/readback.rs"]
pub(crate) mod readback;
