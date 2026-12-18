//! The package install a managed test world gets, so the packages that own
//! zone overrides register them as they do in a game world.

use acacia_app::{App, MinimalPlugins};
use acacia_ecs::World;

use crate::RuntimeConfig;
use crate::plugins::base::{add_package_plugins_before_gpu, add_world_plugins};

/// Make every transient test world the navigation fixtures create run the
/// package install before it is pinned.
pub(crate) fn install_packages_in_test_worlds() {
    acacia_navigation3d_ffi::install_world_packages_with(install_packages);
}

/// The ids of the enabled packages whose install registers zone overrides.
fn zone_packages() -> Vec<String> {
    [
        #[cfg(feature = "acacia-audio")]
        "acacia-audio",
        #[cfg(feature = "acacia-environment3d")]
        "acacia-environment3d",
        #[cfg(feature = "acacia-post")]
        "acacia-post",
        #[cfg(feature = "acacia-rendering")]
        "acacia-rendering",
        #[cfg(feature = "acacia-rendering3d")]
        "acacia-rendering3d",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

/// Install the zone-owning packages into `world` the way the player's
/// composition does before its graphics device exists.
fn install_packages(world: &mut World) {
    let config = RuntimeConfig {
        engine_packages: zone_packages(),
        ..RuntimeConfig::default()
    };
    let mut app = App::new();
    std::mem::swap(&mut app.world, world);
    app.add_plugins(MinimalPlugins);
    add_world_plugins(&mut app);
    add_package_plugins_before_gpu(&mut app, &config);
    #[cfg(all(feature = "acacia-post", not(feature = "server")))]
    if config.has_package("acacia-post") {
        acacia_post::install_fullscreen_pipelines(&mut app.world);
    }
    std::mem::swap(&mut app.world, world);
}
