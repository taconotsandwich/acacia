#[path = "plugins/base.rs"]
pub(crate) mod base;
#[path = "plugins/packages.rs"]
pub(crate) mod packages;
#[path = "plugins/pipeline.rs"]
#[cfg(not(target_arch = "wasm32"))]
mod pipeline;
#[path = "plugins/render.rs"]
pub(crate) mod render;
#[path = "plugins/tail.rs"]
pub(crate) mod tail;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use pipeline::add_platform_plugins_for_config;
#[cfg(all(not(target_arch = "wasm32"), feature = "test-fixtures", feature = "scripting"))]
pub(crate) use pipeline::add_platform_plugins_from_gpu;
