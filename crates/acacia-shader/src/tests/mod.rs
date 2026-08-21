use super::*;

#[test]
fn plugin_registers_baked_variant_cache() {
    let plugin = ShaderPlugin::new(Arc::new(ShaderLibrary::new()));
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    plugin.build(&mut app);
    let _ = app.world.resource::<ShaderVariantCache>();
}
