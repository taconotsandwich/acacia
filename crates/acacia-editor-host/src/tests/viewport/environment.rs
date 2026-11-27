//! The environment's plugin in the World View, standing in for the
//! acacia-environment3d package's editor, which this crate does not link.

use acacia_app::App;

use crate::viewport_world::plugins::{VIEWPORT_WORLD_PLUGINS, ViewportWorldPlugins};

#[linkme::distributed_slice(VIEWPORT_WORLD_PLUGINS)]
static ENVIRONMENT: ViewportWorldPlugins = ViewportWorldPlugins {
    package: "acacia-environment3d",
    order: 20,
    add: add_environment,
};

fn add_environment(app: &mut App) {
    app.add_plugin(acacia_environment::EnvironmentPlugin);
}
