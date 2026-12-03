use acacia_app::App;

pub(super) fn add_core_plugins(app: &mut App) {
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    #[cfg(feature = "profiler")]
    app.add_plugin(acacia_app::ProfilerPlugin);
    #[cfg(any(feature = "scripting", all(not(target_arch = "wasm32"), feature = "scripting-rs")))]
    acacia_node::plugin::SceneAssetReferences::register(&mut app.world, crate::scene_assets::collect);
    // Zones belong to every 2D and 3D game, whichever packages consume them.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    acacia_zone::Zones::install(&mut app.world);
    #[cfg(feature = "profiler")]
    if app.world.get_resource::<acacia_app::ProfilerConfigRes>().is_none() {
        app.add_plugin(acacia_app::ProfilerPlugin);
    }
    #[cfg(feature = "scripting")]
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
}

#[cfg(all(test, any(feature = "dimension-2d", feature = "dimension-3d")))]
#[path = "../../tests/plugins/base/core/mod.rs"]
mod tests;
