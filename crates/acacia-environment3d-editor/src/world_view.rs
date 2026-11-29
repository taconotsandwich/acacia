//! The environment's plugin in the World View's app.

use acacia_app::App;
use acacia_editor_host::world_view::plugins::ViewportWorldPlugins;

const ENVIRONMENT: ViewportWorldPlugins = ViewportWorldPlugins {
    package: "acacia-environment3d",
    order: 20,
    add: add_environment,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ENVIRONMENT);
}

fn add_environment(app: &mut App) {
    app.add_plugin(acacia_environment::EnvironmentPlugin);
}

#[cfg(test)]
#[path = "tests/world_view.rs"]
mod tests;
