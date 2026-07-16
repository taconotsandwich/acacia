use acacia_app::App;

pub(super) fn add_core_plugins(app: &mut App) {
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    #[cfg(feature = "scripting")]
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
}
