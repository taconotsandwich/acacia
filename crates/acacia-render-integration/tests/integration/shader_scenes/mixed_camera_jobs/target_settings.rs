//! A Camera3D drawing after the render target settings change under it.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_app::{App, SettingsProvider};
use acacia_core::{Asset, AssetId, Color};
use acacia_ecs::{IncludeInactive, WorldTransform3D};
use acacia_gpu::{BindGroupStore, GpuDevice, TextureStore};
use acacia_loader::{AssetServer, Catalog, CatalogEntry, GroupDescriptor, GroupId};
use acacia_material::{CameraUniformBuffer, Material, SkyboxPipelineRes};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::material::{MaterialInstance, MaterialInstanceDescriptor, MaterialShader, MaterialShaderDescriptor};
use acacia_render::{
    AcaciaRenderPipelineAsset, AcaciaRenderer, CameraClearMode, RenderTargetConfig, RenderTargetSettings, RenderingPath,
};
use acacia_render3d::skybox::Skybox;
use acacia_render3d::{Camera3D, MaterialId, MeshRenderer};
use acacia_rendering_shader_aot::{compile_material_instance_descriptor, compile_material_shader_descriptor};
use acacia_shader::{Shader, ShaderLibrary, ShaderLoader, ShaderVariantCache};
use acacia_shader_aot::{ProjectShaderSource, SURFACE_SHADER_IMPORT, build_player_shader_library};
use glam::{Quat, Vec3};

use super::{
    Extra, NO_EXTRA, Pixel, fill_green, glowing_blue, loaded, pixel, render, shader_backend, unlit_blue,
    world_space_app, world_space_pixels,
};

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
    path: Option<RenderingPath>,
    extra: Extra,
) -> [[u8; 4]; 3] {
    let (mut app, target, _, _) = world_space_app(gpu, 1, box_material.clone(), extra);
    if let Some(path) = path {
        app.world.resource_mut::<AcaciaRenderer>().shape_for(Some(path));
    }
    render(&mut app, &target, gpu);
    let settings = AcaciaRenderPipelineAsset {
        render_target: RenderTargetConfig {
            sample_count: Some(4),
            ..RenderTargetConfig::default()
        },
        ..AcaciaRenderPipelineAsset::default()
    };
    let apply = settings.prepare_apply(&app.world).unwrap();
    apply(&mut app.world);
    fill_green(&app, &target, gpu);
    let pixels = render(&mut app, &target, gpu);
    [8, 24, 40].map(|x| pixel(&pixels, x))
}

/// Check that the [`world_space_pixels`] with the box drawn in
/// `box_material`, the pipeline shaped for `path` and what `extra` adds
/// are the same after switching to 4x as at 1x, where they are `want`.
fn check_same_after_switching_to_4x<M: Material + Clone>(
    gpu: &GpuDevice,
    box_material: &M,
    path: Option<RenderingPath>,
    extra: Extra,
    want: [Pixel; 3],
) {
    let single = world_space_pixels(gpu, 1, box_material, path, &[], extra);
    assert!(
        want.iter().zip(single).all(|(want, got)| want.matches(got)),
        "got {single:?} at 1x, want {want:?}"
    );
    assert_eq!(pixels_after_switching_to_4x(gpu, box_material, path, extra), single);
}

#[test]
fn a_forward_camera3d_renders_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The forward path, as in the test drawing it at 4x from the start.
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_after_switching_to_4x(&gpu, &unlit_blue(), Some(RenderingPath::Forward), NO_EXTRA, want);
}

#[test]
fn a_deferred_camera3d_renders_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_after_switching_to_4x(&gpu, &glowing_blue(), None, NO_EXTRA, want);
}

#[test]
fn a_forward_camera3d_draws_its_skybox_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_after_switching_to_4x(&gpu, &unlit_blue(), Some(RenderingPath::Forward), RED_SKY, want);
}

#[test]
fn a_deferred_camera3d_draws_its_skybox_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_after_switching_to_4x(&gpu, &glowing_blue(), None, RED_SKY, want);
}

#[test]
fn a_forward_camera3d_draws_a_project_material_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Bluish];
    check_same_after_switching_to_4x(
        &gpu,
        &unlit_blue(),
        Some(RenderingPath::Forward),
        PROJECT_MATERIAL_BOX,
        want,
    );
}

#[test]
fn a_deferred_camera3d_draws_a_project_material_the_same_after_switching_to_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Bluish];
    check_same_after_switching_to_4x(&gpu, &glowing_blue(), None, PROJECT_MATERIAL_BOX, want);
}

/// Give the app a skybox of a red cubemap, built for the app's targets the
/// way loading the skybox feature asset builds it, and have its Camera3D
/// draw it.
fn red_sky(app: &mut App) {
    let intensity = 1.0 / super::emissive::default_pre_exposure();
    let gpu = app.world.resource::<GpuDevice>().clone();
    let cubemap = app.world.resource_mut::<TextureStore>().create(
        &gpu,
        &acacia_rhi::TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 6,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
        )
        .with_label("red_sky"),
    );
    let skybox = {
        let textures = app.world.resource::<TextureStore>();
        let texture = textures.texture(cubemap).unwrap();
        for face in 0..6 {
            gpu.write_texture(
                acacia_gpu::api::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: acacia_rhi::Origin3d { x: 0, y: 0, z: face },
                    aspect: acacia_rhi::TextureAspect::All,
                },
                &[255, 0, 0, 255],
                acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                acacia_rhi::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            )
            .unwrap();
        }
        let view = texture.create_view(&acacia_rhi::TextureViewDescriptor {
            label: Some("red_sky".into()),
            dimension: Some(acacia_rhi::TextureViewDimension::Cube),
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
        .for_each_component_mut::<Camera3D>(IncludeInactive, |_, mut camera| {
            camera.set_clear_mode(CameraClearMode::Sky);
        });
}

/// The [`project_box`] in blue.
pub(super) fn project_material_box(app: &mut App) -> acacia_core::Entity {
    project_box(app, Color::new(0.0, 0.0, 1.0, 1.0))
}

/// Spawn a box at z = 10 right of the blue one, over the sprite, in a
/// project material whose `tint` is saved as `tint` and drawn by its shader,
/// compiled and baked the way a project build bakes it and loaded through the
/// app's asset server.
pub(super) fn project_box(app: &mut App, tint: Color) -> acacia_core::Entity {
    let descriptor: MaterialShaderDescriptor = serde_json::from_value(serde_json::json!({
        "schema": acacia_render::material::MATERIAL_SHADER_SCHEMA,
        "shader": "33333333-3333-3333-3333-333333333333",
        "properties": [{
            "kind": "color",
            "name": "tint",
            "default": {"color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}
        }],
        "passes": [{
            "name": "surface",
            "vertex_entry": "vs_surface",
            "fragment_entry": "fs_surface"
        }]
    }))
    .unwrap();
    let source = ProjectShaderSource {
        surface: None,
        library_key: format!("project://{}", descriptor.shader.id()),
        virtual_path: "assets/shaders/tint.wgsl".to_string(),
        source: format!(
            r#"#import "{SURFACE_SHADER_IMPORT}"

struct Material {{
    tint: vec4<f32>,
}}

@group(3) @binding(0)
var<uniform> material: Material;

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
    return material.tint;
}}
"#
        ),
    };
    let material_shader = compile_material_shader_descriptor(&descriptor, &source, &BTreeMap::new())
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
    app.world.insert_resource(ShaderVariantCache::new(Arc::new(library)));
    let shader = built.into_iter().find_map(|built| built.asset).unwrap();
    let material_shader_id = AssetId::new();
    let instance_descriptor: MaterialInstanceDescriptor = serde_json::from_value(serde_json::json!({
        "schema": acacia_render::material::MATERIAL_INSTANCE_SCHEMA,
        "shader": material_shader_id,
        "properties": {"tint": {"color": {"r": tint.r, "g": tint.g, "b": tint.b, "a": tint.a}}}
    }))
    .unwrap();
    let instance = compile_material_instance_descriptor(&instance_descriptor, material_shader_id, &material_shader)
        .unwrap_or_else(|error| panic!("{error}"));

    let instance_id = AssetId::new();
    let shader_id = material_shader.shader.id();
    let mut server = app.world.resource_mut::<AssetServer>();
    server.register_loader(ShaderLoader);
    server.add_catalog(ProjectCatalog(vec![
        entry::<Shader>(shader_id, "assets/shaders/tint.wgsl"),
        entry::<MaterialShader>(material_shader_id, "assets/shaders/tint.acaciadata"),
        entry::<MaterialInstance>(instance_id, "assets/materials/tint.acaciadata"),
    ]));
    // Each after what it depends on, so each load completes in one pass.
    server.load_from_bytes::<Shader>(shader_id, &acacia_shader::engine::encode_shader(&shader).unwrap());
    server.load_from_bytes::<MaterialShader>(material_shader_id, &baked(&material_shader));
    server.process_dependencies();
    server.load_from_bytes::<MaterialInstance>(instance_id, &baked(&instance));
    server.process_dependencies();

    let project_box = app.world.spawn();
    app.world.add_component(
        project_box,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world.add_component(
        project_box,
        MeshRenderer::default().with_material(MaterialId(instance_id)),
    );
    app.world.add_component(
        project_box,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vec3::new(16.0, 0.0, 10.0))
            .with_local_rotation(Quat::IDENTITY)
            .with_local_scale(Vec3::new(32.0, 32.0, 1.0))
            .to_world(),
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
