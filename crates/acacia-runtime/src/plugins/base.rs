use acacia_app::App;

use crate::RuntimeConfig;

#[path = "base/core.rs"]
mod core;
#[path = "base/domain.rs"]
mod domain;
#[path = "base/media.rs"]
mod media;
#[cfg(all(
    test,
    feature = "acacia-video",
    feature = "acacia-rendering",
    not(feature = "server"),
    any(target_os = "linux", target_os = "windows")
))]
pub(crate) use media::install_video_backends_once;
// Only the native plugin pipeline installs video backends.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use media::install_video_backends;
pub(crate) use media::start_audio_output;
#[path = "base/render_support.rs"]
mod render_support;

pub(crate) fn add_platform_plugins_before_gpu(app: &mut App, config: &RuntimeConfig) {
    core::add_core_plugins(app);
    add_package_plugins_before_gpu(app, config);
}

/// The plugins every world carries, the scripting host aside.
#[cfg(all(feature = "test-fixtures", feature = "scripting"))]
pub(crate) fn add_world_plugins(app: &mut App) {
    core::add_world_plugins(app);
}

/// The packages' plugins that build without a graphics device, on top of the
/// core plugins.
pub(crate) fn add_package_plugins_before_gpu(app: &mut App, config: &RuntimeConfig) {
    render_support::add_render_asset_plugins(app, config);
    domain::add_domain_plugins(app, config);
    media::add_media_plugins(app, config);
    render_support::add_renderer_plugin(app, config);
}
