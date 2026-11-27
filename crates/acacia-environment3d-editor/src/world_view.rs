//! The environment's plugin in the World View's app.

use acacia_app::App;
use acacia_editor_host::viewport_world::plugins::{VIEWPORT_WORLD_PLUGINS, ViewportWorldPlugins};

#[linkme::distributed_slice(VIEWPORT_WORLD_PLUGINS)]
static ENVIRONMENT: ViewportWorldPlugins = ViewportWorldPlugins {
    package: "acacia-environment3d",
    order: 20,
    add: add_environment,
};

fn add_environment(app: &mut App) {
    app.add_plugin(acacia_environment::EnvironmentPlugin);
}

#[cfg(test)]
#[path = "tests/world_view.rs"]
mod tests;
