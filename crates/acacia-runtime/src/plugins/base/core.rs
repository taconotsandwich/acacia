use acacia_app::App;

pub(super) fn add_core_plugins(app: &mut App) {
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    #[cfg(any(
        feature = "scripting",
        all(not(target_arch = "wasm32"), feature = "scripting-rs")
    ))]
    acacia_node::plugin::SceneAssetReferences::register(
        &mut app.world,
        crate::scene_assets::collect,
    );
    #[cfg(feature = "scripting")]
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
}
