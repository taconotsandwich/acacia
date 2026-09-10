use acacia_app::App;

use crate::RuntimeConfig;

#[path = "base/core.rs"]
mod core;
#[path = "base/domain.rs"]
mod domain;
#[path = "base/media.rs"]
mod media;
pub(crate) use media::start_audio_output;
#[path = "base/render_support.rs"]
mod render_support;

pub(crate) fn add_platform_plugins_before_gpu(app: &mut App, config: &RuntimeConfig) {
    core::add_core_plugins(app);
    render_support::add_render_asset_plugins(app, config);
    domain::add_domain_plugins(app, config);
    media::add_media_plugins(app, config);
    render_support::add_renderer_plugin(app, config);
}
