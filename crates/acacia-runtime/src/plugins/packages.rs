use acacia_app::App;

use crate::RuntimeConfig;

#[path = "packages/data.rs"]
mod data;
#[path = "packages/render2d.rs"]
mod render2d;
#[path = "packages/window_bridge.rs"]
mod window_bridge;

pub(crate) fn apply_runtime_config(app: &mut App, config: &RuntimeConfig) {
    data::add_package_data_plugins(app, config);
    render2d::add_package_render_plugins(app, config);
}
