use super::*;

#[test]
fn graphics_install_makes_baked_shaders_available_before_device_creation() {
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    let config = RuntimeConfig::default();

    install(&mut app, &config).expect("install the linked backend's baked shaders");

    assert_eq!(
        *app.world.resource::<acacia_gpu::GraphicsConfig>(),
        config.graphics.to_gpu_config()
    );
    assert!(app.world.get_resource::<acacia_gpu::GpuDevice>().is_none());
    let shaders = app.world.resource::<acacia_shader::ShaderVariantCache>();
    let baked =
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!("ACACIA_SHADER_LIBRARY_PATH")))
            .unwrap();
    assert_eq!(shaders.library().len(), baked.len());
    for (key, package) in baked.iter() {
        let installed = shaders.library().package(key).unwrap();
        assert_eq!(installed.artifacts(), package.artifacts());
    }
}

#[test]
fn the_graphics_backend_env_names_the_device_backend() {
    let config = RuntimeConfig::default();
    let manifest = config.graphics.to_gpu_config();
    assert_eq!(gpu_config(&config, None).unwrap(), manifest);
    for (value, backend) in [
        ("native", acacia_gpu::GraphicsBackendPreference::Native),
        ("wgpu", acacia_gpu::GraphicsBackendPreference::Wgpu),
    ] {
        assert_eq!(
            gpu_config(&config, Some(OsStr::new(value))).unwrap(),
            acacia_gpu::GraphicsConfig {
                backend,
                ..manifest.clone()
            }
        );
    }
}

#[test]
fn other_graphics_backend_env_values_are_rejected() {
    let config = RuntimeConfig::default();
    for value in ["", "Native", "metal", "vulkan"] {
        assert_eq!(
            gpu_config(&config, Some(OsStr::new(value))).unwrap_err(),
            format!("ACACIA_GRAPHICS_BACKEND must be 'native' or 'wgpu', found {value:?}")
        );
    }
}
