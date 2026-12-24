use acacia_app::App;

pub(super) fn add_core_plugins(app: &mut App) {
    add_world_plugins(app);
    #[cfg(feature = "scripting")]
    {
        crate::package_ffi::register();
        app.add_plugin(acacia_script_cs::ScriptingPlugin);
    }
}

/// The plugins every world carries, the scripting host aside.
pub(super) fn add_world_plugins(app: &mut App) {
    app.add_plugin(acacia_node::NodePlugin);
    // Splines are node components of every 2D and 3D game; they follow the
    // node runtime so their descriptors come right after its own.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    acacia_spline::engine::install_splines(&mut app.world);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    #[cfg(feature = "profiler")]
    app.add_plugin(acacia_inspection::profiler_provider::ProfilerInspectionPlugin);
    #[cfg(any(feature = "scripting", all(not(target_arch = "wasm32"), feature = "scripting-rs")))]
    acacia_node::plugin::SceneAssetReferences::register(&mut app.world, crate::scene_assets::collect);
    // Zones belong to every 2D and 3D game, whichever packages consume them.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    acacia_zone::engine::install_zones(&mut app.world);
}

#[cfg(all(test, any(feature = "dimension-2d", feature = "dimension-3d")))]
#[path = "../../tests/plugins/base/core/mod.rs"]
mod tests;
