#[path = "plugins/base.rs"]
pub(crate) mod base;
#[path = "plugins/packages.rs"]
pub(crate) mod packages;
#[path = "plugins/pipeline.rs"]
mod pipeline;
#[path = "plugins/render.rs"]
pub(crate) mod render;
#[path = "plugins/tail.rs"]
pub(crate) mod tail;

pub(crate) use pipeline::add_platform_plugins_for_config;
