//! A Camera3D drawing after the render target settings change under it.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_app::{App, SettingsProvider};
use acacia_core::{Asset, AssetId};
use acacia_ecs::{GlobalTransform3D, IncludeInactive};
use acacia_gpu::{BindGroupStore, GpuDevice, TextureStore};
use acacia_loader::{AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId};
use acacia_material::{
    CameraUniformBuffer, Material, MaterialInstance, MaterialInstanceDescriptor, MaterialShader,
    MaterialShaderDescriptor, SkyboxPipelineRes,
};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::{
    CameraClearMode, RenderPipeline, RenderPipelineSettings, RenderTargetConfig,
    RenderTargetSettings,
};
use acacia_render3d::skybox::Skybox;
use acacia_render3d::{Camera3D, MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_rendering3d_shader_aot::{
    compile_material_instance_descriptor, compile_material_shader_descriptor,
};
use acacia_shader::{Shader, ShaderLibrary, ShaderLoader, ShaderVariantCache};
use acacia_shader_aot::{ProjectShaderSource, SURFACE_SHADER_IMPORT, build_player_shader_library};
use glam::{Quat, Vec3};

use super::{
    Extra, NO_EXTRA, Pixel, fill_green, glowing_blue, loaded, pixel, render, shader_backend,
    unlit_blue, world_space_app, world_space_pixels,
};

/// The features an unshadowed forward path draws without.
const FORWARD: [&str; 3] = [
    "acacia::gbuffer",
    "acacia::deferred_lighting",
    "acacia::shadow_csm",
];

/// A red sky in place of the Camera3D's red clear, which a skybox clears
/// black, so the sky shows only where the skybox pass draws.
const RED_SKY: Extra = Extra {
    registries: &[],
    setup: red_sky,
};

/// A box right of the blue one, over the sprite, in a project material
/// drawing it blue.
const PROJECT_MATERIAL_BOX: Extra = Extra {
    registries: &[],
    setup: |app| {
        project_material_box(app);
    },
};

/// The [`world_space_pixels`] of an app built and drawn at 1x whose project
/// settings then turn on 4x multisampling, the way loading or editing the
/// project settings does after the plugins are built.
fn pixels_after_switching_to_4x<M: Material + Clone>(
    gpu: &GpuDevice,
    box_material: &M,
    disabled: &[&str],
    extra: Extra,
) -> [[u8; 4]; 3] {
    let (mut app, target, _, _) = world_space_app(gpu, 1, box_material.clone(), extra);
    let pipeline = app.world.resource_mut::<RenderPipeline>();
    for &id in disabled {
        pipeline.set_feature_enabled(id, false);
    }
    render(&mut app, &target, gpu);
    let settings = RenderPipelineSettings {
        render_target: RenderTargetConfig {
            sample_count: Some(4),
            ..RenderTargetConfig::default()
        },
        ..RenderPipelineSettings::default()
    };
    let apply = settings.prepare_apply(&app.world).unwrap();
    apply(&mut app.world);
    fill_green(&app, &target, gpu);
    let pixels = render(&mut app, &target, gpu);
    [8, 24, 40].map(|x| pixel(&pixels, x))
}

/// Check that the [`world_space_pixels`] with the box drawn in
/// `box_material`, the features `disabled` turned off and what `extra` adds
/// are the same after switching to 4x as at 1x, where they are `want`.
fn check_same_after_switching_to_4x<M: Material + Clone>(
    gpu: &GpuDevice,
    box_material: &M,
    disabled: &[&str],
    extra: Extra,
    want: [Pixel; 3],
) {
    let single = world_space_pixels(gpu, 1, box_material, disabled, extra);
    assert!(
        want.iter().zip(single).all(|(want, got)| want.matches(got)),
        "got {single:?} at 1x, want {want:?}"
    );
    assert_eq!(
        pixels_after_switching_to_4x(gpu, box_material, disabled, extra),
        single
    );
}

#[test]
fn a_forward_camera3d_renders_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The forward path, as in the test drawing it at 4x from the start.
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_after_switching_to_4x(&gpu, &unlit_blue(), &FORWARD, NO_EXTRA, want);
}

#[test]
fn a_deferred_camera3d_renders_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_after_switching_to_4x(&gpu, &glowing_blue(), &[], NO_EXTRA, want);
}

#[test]
fn a_forward_camera3d_draws_its_skybox_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_after_switching_to_4x(&gpu, &unlit_blue(), &FORWARD, RED_SKY, want);
}

#[test]
fn a_deferred_camera3d_draws_its_skybox_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_after_switching_to_4x(&gpu, &glowing_blue(), &[], RED_SKY, want);
}

#[test]
fn a_forward_camera3d_draws_a_project_material_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Bluish];
    check_same_after_switching_to_4x(&gpu, &unlit_blue(), &FORWARD, PROJECT_MATERIAL_BOX, want);
}

#[test]
fn a_deferred_camera3d_draws_a_project_material_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Bluish];
    check_same_after_switching_to_4x(&gpu, &glowing_blue(), &[], PROJECT_MATERIAL_BOX, want);
}

/// Give the app a skybox of a red cubemap, built for the app's targets the
/// way loading the skybox feature asset builds it, and have its Camera3D
/// draw it.
fn red_sky(app: &mut App) {
    let intensity = 1.0 / super::emissive::default_pre_exposure();
    let gpu = app.world.resource::<GpuDevice>().clone();
    let cubemap = app.world.resource_mut::<TextureStore>().create(
        &gpu,
        &acacia_gpu::TextureDescriptor {
            label: "red_sky",
            size: acacia_gpu::api::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
            format: acacia_gpu::api::TextureFormat::Rgba8Unorm,
            usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
                | acacia_gpu::api::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
        },
    );
    let skybox = {
        let textures = app.world.resource::<TextureStore>();
        let texture = textures.texture(cubemap).unwrap();
        for face in 0..6 {
            gpu.write_texture(
                acacia_gpu::api::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: acacia_gpu::api::Origin3d {
                        x: 0,
                        y: 0,
                        z: face,
                    },
                    aspect: acacia_gpu::api::TextureAspect::All,
                },
                &[255, 0, 0, 255],
                acacia_gpu::api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                acacia_gpu::api::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            )
            .unwrap();
        }
        let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
            label: Some("red_sky"),
            dimension: Some(acacia_gpu::api::TextureViewDimension::Cube),
            array_layer_count: Some(6),
            ..Default::default()
        });
        let bind_groups = app.world.resource::<BindGroupStore>();
        let camera = app.world.resource::<CameraUniformBuffer>();
        let shaders = app.world.resource::<ShaderVariantCache>();
        SkyboxPipelineRes::new(
            &gpu,
            shaders.library(),
            bind_groups.get_layout(camera.layout).unwrap(),
            &view,
            intensity,
            0.0,
            &app.world.resource::<RenderTargetSettings>(),
        )
        .unwrap()
    };
    app.world.insert_resource(skybox);
    app.world.insert_resource(Skybox {
        cubemap,
        intensity,
        rotation: 0.0,
        enabled: true,
    });
    app.world
        .for_each_component_mut::<Camera3D>(IncludeInactive, |_, camera| {
            camera.clear_mode = CameraClearMode::Sky;
        });
}

/// Spawn a box at z = 10 right of the blue one, over the sprite, in a
/// project material whose shader draws it blue, compiled and baked the way a
/// project build bakes it and loaded through the app's asset server.
pub(super) fn project_material_box(app: &mut App) -> acacia_core::Entity {
    let descriptor: MaterialShaderDescriptor = serde_json::from_value(serde_json::json!({
        "schema": 1,
        "shader": "33333333-3333-3333-3333-333333333333",
        "passes": [{
            "name": "surface",
            "vertex_entry": "vs_surface",
            "fragment_entry": "fs_surface"
        }]
    }))
    .unwrap();
    let source = ProjectShaderSource {
        library_key: format!("project://{}", descriptor.shader.id()),
        virtual_path: "assets/shaders/blue.wgsl".to_string(),
        source: format!(
            r#"#import "{SURFACE_SHADER_IMPORT}"

@vertex
fn vs_surface(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

// Display-referred, as the engine's unlit shader writes its color.
@fragment
fn fs_surface(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    return vec4<f32>(0.0, 0.0, 1.0, 1.0);
}}
"#
        ),
    };
    let material_shader =
        compile_material_shader_descriptor(&descriptor, &source, &BTreeMap::new())
            .unwrap_or_else(|error| panic!("{error}"));
    let gpu = app.world.resource::<GpuDevice>().clone();
    let (project, built) = build_player_shader_library(
        &[],
        std::slice::from_ref(&source),
        &[],
        &[shader_backend(&gpu)],
        None,
        &|| false,
    )
    .unwrap();
    // The app's shaders and the project's, as a project build packs them.
    let library = {
        let shaders = app.world.resource::<ShaderVariantCache>();
        ShaderLibrary::from_packages(
            shaders
                .library()
                .iter()
                .chain(project.iter())
                .map(|(key, package)| (key.clone(), package.clone())),
        )
        .unwrap()
    };
    app.world
        .insert_resource(ShaderVariantCache::new(Arc::new(library)));
    let shader = built.into_iter().find_map(|built| built.asset).unwrap();
    let material_shader_id = AssetId::new();
    let instance_descriptor: MaterialInstanceDescriptor =
        serde_json::from_value(serde_json::json!({
            "schema": 1,
            "shader": material_shader_id,
            "properties": {}
        }))
        .unwrap();
    let instance = compile_material_instance_descriptor(
        &instance_descriptor,
        material_shader_id,
        &material_shader,
    )
    .unwrap_or_else(|error| panic!("{error}"));

    let instance_id = AssetId::new();
    let shader_id = material_shader.shader.id();
    let server = app.world.resource_mut::<AssetServer>();
    server.register_loader(ShaderLoader);
    server.add_catalog(ProjectCatalog(vec![
        entry::<Shader>(shader_id, "assets/shaders/blue.wgsl"),
        entry::<MaterialShader>(material_shader_id, "assets/shaders/blue.acaciadata"),
        entry::<MaterialInstance>(instance_id, "assets/materials/blue.acaciadata"),
    ]));
    // Each after what it depends on, so each load completes in one pass.
    server.load_from_bytes::<Shader>(shader_id, &shader.encode().unwrap());
    server.load_from_bytes::<MaterialShader>(material_shader_id, &baked(&material_shader));
    server.process_dependencies();
    server.load_from_bytes::<MaterialInstance>(instance_id, &baked(&instance));
    server.process_dependencies();

    let project_box = app.world.spawn();
    app.world.add_component(
        project_box,
        MeshFilter3D {
            mesh: loaded(cube_mesh()),
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        project_box,
        MeshRenderer3D {
            material: MaterialId(instance_id),
            ..Default::default()
        },
    );
    app.world.add_component(
        project_box,
        GlobalTransform3D {
            position: Vec3::new(16.0, 0.0, 10.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::new(32.0, 32.0, 1.0),
        },
    );
    project_box
}

/// `value` in the binary form a project build bakes an asset in.
fn baked<T: serde::Serialize>(value: &T) -> Vec<u8> {
    acacia_binary::binary_value::encode(&acacia_binary::to_value(value).unwrap()).unwrap()
}

/// The catalog entry naming the asset `id` of type `T` at the project path
/// `path`.
fn entry<T: Asset>(id: AssetId, path: &str) -> CatalogEntry {
    CatalogEntry {
        asset_id: id,
        type_name: T::TYPE_NAME.to_string(),
        content_group: GroupId(0),
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: Vec::new(),
        keys: vec![format!("project://{path}")],
        labels: Vec::new(),
    }
}

/// The catalog of a project build holding only its entries, whose payloads
/// the test loads itself.
struct ProjectCatalog(Vec<CatalogEntry>);

impl Catalog for ProjectCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        self.0.iter().find(|entry| entry.asset_id == id)
    }

    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.0
            .iter()
            .find(|entry| entry.keys.iter().any(|entry_key| entry_key == key))
    }

    fn resolve_label(&self, _label: &str) -> Vec<&CatalogEntry> {
        Vec::new()
    }

    fn group_descriptor(&self, _id: GroupId) -> Option<&GroupDescriptor> {
        None
    }

    fn all_entries(&self) -> &[CatalogEntry] {
        &self.0
    }
}

mod environment_effects;
