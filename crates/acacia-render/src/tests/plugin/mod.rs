use super::*;
use acacia_gpu::TextureFormat;

#[test]
fn the_render_core_keeps_the_target_settings_set_before_it() {
    let settings = RenderTargetSettings {
        hdr_format: TextureFormat::Rgba32Float,
        sample_count: 4,
        ..RenderTargetSettings::default()
    };
    let mut app = App::new();
    app.add_resource(settings);
    app.add_plugin(RenderCorePlugin);
    assert_eq!(*app.world.resource::<RenderTargetSettings>(), settings);
}

#[test]
fn the_render_core_inserts_the_default_target_settings() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    assert_eq!(
        *app.world.resource::<RenderTargetSettings>(),
        RenderTargetSettings::default()
    );
}

#[cfg(feature = "dimension-3d")]
mod teleport;
