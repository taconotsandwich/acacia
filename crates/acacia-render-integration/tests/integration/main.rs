//! Cross-package rendering, post-processing, UI overlay, particle dimension,
//! and shader scene integration suites.

#[cfg(all(feature = "acacia-environment3d", feature = "acacia-tilemap"))]
#[path = "../../../acacia-shader-test-support/src/fixtures/capture_outputs.rs"]
mod capture_outputs;
#[cfg(feature = "acacia-compute")]
#[path = "../../../acacia-shader-test-support/src/fixtures/compute_kernel.rs"]
mod compute_kernel;
#[cfg(feature = "acacia-environment3d")]
#[path = "../../../acacia-shader-test-support/src/fixtures/hdr_readback.rs"]
mod hdr_readback;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-rendering3d"))]
#[path = "../../../acacia-shader-test-support/src/fixtures/lighting.rs"]
mod lighting;
#[cfg(feature = "acacia-rendering")]
mod package_shaders;
#[cfg(feature = "acacia-rendering")]
mod shader_browser;
#[cfg(feature = "acacia-rendering")]
mod shader_library;
#[cfg(any(
    feature = "acacia-animation2d",
    feature = "acacia-compute",
    feature = "acacia-rendering3d",
    feature = "acacia-tilemap"
))]
mod shader_scenes;
#[cfg(feature = "acacia-rendering")]
mod shader_selection;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-rendering3d"))]
#[path = "../../../acacia-shader-test-support/src/fixtures/uniform_sky.rs"]
mod uniform_sky;

#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    feature = "acacia-ui"
))]
mod authored_merge;
#[cfg(all(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
mod particle_dimensions;
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-post"))]
mod post2d_chain;
#[cfg(all(feature = "acacia-rendering3d", feature = "acacia-ui"))]
mod post3d_chain;
