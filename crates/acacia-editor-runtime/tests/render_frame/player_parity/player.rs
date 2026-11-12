use std::path::Path;
use std::sync::Arc;

use acacia_app::App;
use acacia_gpu::{GpuDevice, TextureStore, read_texture_rgba8};
use acacia_gpu_test_support::gpu_or_skip;
use acacia_loader::{
    GraphicsManifest, GraphicsPreference, RuntimeManifest,
    SoftwareAdapterPolicy as ManifestAdapterPolicy,
};
use acacia_node::{
    NodeComponentRegistry, NodeFile, canonicalize_node_components, load_node_file_into_world,
};
use acacia_render::ScreenSize;
use acacia_render::frame_target::{FrameTarget, FrameTargetDescriptor};
use acacia_window::{WindowState, Windows};

use super::{ImportedAsset, pack};

pub(crate) struct PlayerFrames {
    pub(crate) app: App,
    width: u32,
    height: u32,
}

pub(crate) fn start_player(
    world: &NodeFile,
    project: &Path,
    assets: &[ImportedAsset],
    data: &Path,
    (width, height): (u32, u32),
) -> Option<PlayerFrames> {
    let manifest =
        acacia_project::manifest::ProjectManifest::load(project).expect("load project manifest");
    let packages = manifest
        .resolve_engine_packages()
        .expect("resolve engine packages")
        .enabled()
        .to_vec();
    let renderers = acacia_render::config::compile_project_renderers(
        project,
        &acacia_asset::ImportTarget::editor(),
        &packages,
    )
    .expect("compile project renderers");
    std::fs::create_dir_all(data).expect("create data");
    std::fs::write(
        data.join("runtime.bin"),
        acacia_loader::binary_manifest::encode(&RuntimeManifest {
            engine_identity: acacia_engine_identity::compiled(),
            project_name: "PlayerParity".to_string(),
            startup_world: None,
            startup_node_bin: None,
            engine_packages: packages,
            project_settings: Vec::new(),
            graphics: GraphicsManifest {
                device_preference: GraphicsPreference::Auto,
                software_adapter: ManifestAdapterPolicy::Forbid,
            },
            max_save_slots: 10,
            persistence_encryption: "none".to_string(),
            persistence_integrity: "none".to_string(),
            persistence_secret_key_env: None,
            embedded_native_plugins: Vec::new(),
            native_plugins: Vec::new(),
            renderers,
        })
        .unwrap(),
    )
    .expect("write runtime manifest");
    pack(data, assets);

    let config = super::super::graphics_config();
    let device = gpu_or_skip(GpuDevice::new_with_config(&config))?;
    let shaders = Arc::new(
        acacia_shader::ShaderLibrary::decode(include_bytes!(env!(
            "ACACIA_EDITOR_RUNTIME_SHADER_LIBRARY_PATH"
        )))
        .expect("decode shader library"),
    );
    let world = world.clone();
    let app = acacia_runtime::build_app(
        acacia_runtime::AppBoot::at(data)
            .graphics(acacia_runtime::PlayerGraphics::Device { device, shaders })
            .prepare(move |app, _| {
                let (canonical, issues) = canonicalize_node_components(
                    &world,
                    &app.world.resource::<NodeComponentRegistry>(),
                );
                if !issues.is_empty() {
                    return Err(issues.join("; "));
                }
                load_node_file_into_world(&mut app.world, &canonical)
                    .map_err(|error| error.to_string())?;
                let primary = {
                    let window = app.world.resource_mut::<WindowState>();
                    window.width = width;
                    window.height = height;
                    window.clone()
                };
                app.world
                    .resource_mut::<Windows>()
                    .sync_primary_state(&primary);
                app.world.insert_resource(ScreenSize { width, height });
                let target = {
                    let gpu = app.world.resource::<GpuDevice>().clone();
                    let textures = app.world.resource_mut::<TextureStore>();
                    FrameTargetDescriptor::game_view(width, height)
                        .with_debug_readback()
                        .create(&gpu, textures)
                };
                app.world.insert_resource(target);
                Ok(())
            }),
    )
    .unwrap_or_else(|error| panic!("boot the player: {error}"));
    Some(PlayerFrames { app, width, height })
}

impl PlayerFrames {
    pub(crate) fn next_frame(&mut self) -> Vec<u8> {
        self.app.update();
        let gpu = self.app.world.resource::<GpuDevice>().clone();
        let target = self.app.world.resource::<FrameTarget>();
        let textures = self.app.world.resource::<TextureStore>();
        let texture = textures
            .texture(target.texture)
            .expect("frame target texture");
        pollster::block_on(read_texture_rgba8(&gpu, texture, self.width, self.height))
    }
}
