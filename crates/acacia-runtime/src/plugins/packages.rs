use acacia_app::App;

use crate::RuntimeConfig;

#[cfg(any(
    feature = "acacia-rendering2d",
    feature = "acacia-animation2d",
    feature = "acacia-tilemap",
    feature = "internal-server-tilemap",
    feature = "acacia-physics2d",
    feature = "acacia-terrain2d",
    feature = "internal-server-terrain2d"
))]
#[path = "packages/data.rs"]
mod data;
#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
#[path = "packages/render2d.rs"]
mod render2d;
#[cfg(all(feature = "acacia-rendering2d", feature = "internal-window", not(feature = "server")))]
#[path = "packages/window_bridge.rs"]
mod window_bridge;

#[cfg(any(
    feature = "acacia-rendering2d",
    feature = "acacia-animation2d",
    feature = "acacia-tilemap",
    feature = "internal-server-tilemap",
    feature = "acacia-physics2d",
    feature = "acacia-terrain2d",
    feature = "internal-server-terrain2d"
))]
pub(crate) fn apply_runtime_config(app: &mut App, config: &RuntimeConfig) {
    data::add_package_data_plugins(app, config);
    #[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
    render2d::add_package_render_plugins(app, config);
}

#[cfg(not(any(
    feature = "acacia-rendering2d",
    feature = "acacia-animation2d",
    feature = "acacia-tilemap",
    feature = "internal-server-tilemap",
    feature = "acacia-physics2d",
    feature = "acacia-terrain2d",
    feature = "internal-server-terrain2d"
)))]
pub(crate) fn apply_runtime_config(_app: &mut App, _config: &RuntimeConfig) {}

#[cfg(test)]
#[path = "../tests/plugins/packages/mod.rs"]
mod tests;
