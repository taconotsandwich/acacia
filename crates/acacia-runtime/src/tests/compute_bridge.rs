use acacia_app::App;
use acacia_core::AssetId;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ecs::system::IntoSystem;
use acacia_ecs::{Resource, System};
use acacia_gpu::api::{ShaderArtifactPackage, ShaderEntryPoint};
use acacia_gpu::compute_shader::{ComputeShaderMetadata, ComputeShaderPackage, ComputeTextureLayout};
use acacia_gpu::{ComputeKernelDescriptor, ComputeShaderRegistry};
use acacia_image::{ImageLoader, Texture};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, TomlCatalog};
use acacia_rhi::{
    ArtifactFormatId, BackendId, ShaderArtifact, ShaderDescriptor, ShaderEntryPointId, ShaderStage, TextureSampleClass,
};

use super::install_compute_texture_resolve_system;

fn asset_catalog(id: AssetId, type_name: &str) -> TomlCatalog {
    let toml = format!(
        "schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
         [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{type_name}\"\n\
         content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
         keys = [\"project://assets/{id}.atex\"]\n"
    );
    TomlCatalog::from_toml(&toml).unwrap()
}

fn shader_package() -> ComputeShaderPackage {
    let shader = ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: None,
            package_digest: [5; 32],
            artifact_digest: [5; 32],
            interface_digest: [5; 32],
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::new(1).unwrap(),
                payload: std::sync::Arc::from([]),
                backend_abi: std::sync::Arc::from([]),
            },
        }],
        vec![ShaderEntryPoint {
            stage: ShaderStage::Compute,
            name: "main".to_string(),
            id: ShaderEntryPointId::new(1, 1).unwrap(),
        }],
        Vec::new(),
    )
    .unwrap();
    let metadata = ComputeShaderMetadata::new(
        vec![ComputeKernelDescriptor {
            name: "main".to_string(),
            workgroup_size: [1, 1, 1],
            bindings: vec![0],
        }],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        vec![ComputeTextureLayout {
            name: "source".to_string(),
            binding: 0,
            sample_type: TextureSampleClass::Float,
        }],
        Vec::new(),
        0,
    )
    .unwrap();
    ComputeShaderPackage::new(shader, metadata).unwrap()
}

#[test]
fn compute_texture_resolve_skips_frames_without_pending_assets() {
    struct Changed(bool);
    impl Resource for Changed {}

    fn check_changed(
        shaders: acacia_ecs::system::param::Res<'_, ComputeShaderRegistry>,
        mut changed: acacia_ecs::system::param::ResMut<'_, Changed>,
    ) {
        changed.0 = shaders.is_changed();
    }

    let mut app = App::new();
    app.add_resource(ComputeShaderRegistry::new());
    install_compute_texture_resolve_system(&mut app);
    app.world.insert_resource(Changed(false));

    let mut reader = check_changed.into_system();
    reader.initialize(&mut app.world);

    // Frame with no compute shaders must not mark the registry changed.
    app.update();
    reader.run(&mut app.world);
    app.update();
    reader.run(&mut app.world);
    assert!(
        !app.world.resource::<Changed>().0,
        "an idle frame with no compute shaders must not mark ComputeShaderRegistry changed"
    );

    // Binding a runtime texture must not enter the pending asset queue.
    let shader = app
        .world
        .resource_mut::<ComputeShaderRegistry>()
        .register_package(shader_package());
    let source = app
        .world
        .resource::<ComputeShaderRegistry>()
        .input(shader, "source")
        .unwrap();
    let runtime_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(7));
    assert_eq!(
        app.world
            .resource_mut::<ComputeShaderRegistry>()
            .set_texture_binding(shader, source, runtime_ref),
        Ok(())
    );
    assert!(
        !app.world
            .resource::<ComputeShaderRegistry>()
            .has_pending_asset_textures()
    );

    app.update();
    reader.run(&mut app.world);
    app.update();
    reader.run(&mut app.world);
    assert!(
        !app.world.resource::<Changed>().0,
        "a runtime texture binding must not cause resolve work or mark ComputeShaderRegistry changed"
    );
}

#[test]
fn compute_texture_resolve_tracks_loading_permanent_errors_and_cleanup() {
    let mut app = App::new();
    app.add_resource(ComputeShaderRegistry::new());
    install_compute_texture_resolve_system(&mut app);

    let loading_id = AssetId::new();
    let wrong_type_id = AssetId::new();
    let unknown_id = AssetId::new();

    let mut server = AssetServer::new();
    server.register_loader(ImageLoader);
    server.add_catalog(asset_catalog(loading_id, <Texture as acacia_core::Asset>::TYPE_NAME));
    server.add_catalog(asset_catalog(wrong_type_id, "acacia.other.asset"));
    app.add_resource(server);

    let shader = app
        .world
        .resource_mut::<ComputeShaderRegistry>()
        .register_package(shader_package());
    let source = app
        .world
        .resource::<ComputeShaderRegistry>()
        .input(shader, "source")
        .unwrap();

    // An unknown asset id fails permanently and leaves the pending queue.
    assert_eq!(
        app.world.resource_mut::<ComputeShaderRegistry>().set_texture_binding(
            shader,
            source,
            texture_ref_from_parts(TextureRefParts::Texture(unknown_id)),
        ),
        Ok(())
    );
    assert!(
        app.world
            .resource::<ComputeShaderRegistry>()
            .has_pending_asset_textures()
    );
    app.update();
    assert!(
        !app.world
            .resource::<ComputeShaderRegistry>()
            .has_pending_asset_textures()
    );
    {
        let shaders = app.world.resource::<ComputeShaderRegistry>();
        let binding = shaders.get(shader).unwrap().texture_bindings.get("source").unwrap();
        assert!(binding.resolve_failed);
        assert!(binding.resolve_error.is_some());
    }

    // A wrong-type catalog entry also fails permanently.
    assert_eq!(
        app.world.resource_mut::<ComputeShaderRegistry>().set_texture_binding(
            shader,
            source,
            texture_ref_from_parts(TextureRefParts::Texture(wrong_type_id)),
        ),
        Ok(())
    );
    app.update();
    assert!(
        !app.world
            .resource::<ComputeShaderRegistry>()
            .has_pending_asset_textures()
    );
    {
        let shaders = app.world.resource::<ComputeShaderRegistry>();
        let binding = shaders.get(shader).unwrap().texture_bindings.get("source").unwrap();
        assert!(binding.resolve_failed);
        assert!(
            binding
                .resolve_error
                .as_deref()
                .is_some_and(|message| message.contains("not a"))
        );
    }

    // Replacing a pending asset with a runtime texture clears the pending queue.
    assert_eq!(
        app.world.resource_mut::<ComputeShaderRegistry>().set_texture_binding(
            shader,
            source,
            texture_ref_from_parts(TextureRefParts::Texture(loading_id)),
        ),
        Ok(())
    );
    assert!(
        app.world
            .resource::<ComputeShaderRegistry>()
            .has_pending_asset_textures()
    );
    assert_eq!(
        app.world.resource_mut::<ComputeShaderRegistry>().set_texture_binding(
            shader,
            source,
            texture_ref_from_parts(TextureRefParts::RuntimeTexture(42)),
        ),
        Ok(())
    );
    assert!(
        !app.world
            .resource::<ComputeShaderRegistry>()
            .has_pending_asset_textures()
    );

    // Destroying a shader clears its pending asset binding.
    assert_eq!(
        app.world.resource_mut::<ComputeShaderRegistry>().set_texture_binding(
            shader,
            source,
            texture_ref_from_parts(TextureRefParts::Texture(loading_id)),
        ),
        Ok(())
    );
    assert!(app.world.resource_mut::<ComputeShaderRegistry>().destroy(shader));
    assert!(
        !app.world
            .resource::<ComputeShaderRegistry>()
            .has_pending_asset_textures()
    );
}
