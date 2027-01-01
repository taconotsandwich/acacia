use acacia_core::{Quaternion, Vector3};
use acacia_ecs::{World, WorldTransform3D};
use acacia_gpu::api::{CommandEncoderDescriptor, RenderPassDepthStencilAttachment, RenderPassDescriptor};
use acacia_gpu::{GpuBufferId, GpuDevice};
use acacia_light3d::SceneLightBuffer;
use acacia_light3d::shadow::{
    LOCAL_SHADOW_NEAR_PLANE, MAX_CASCADES, MAX_LOCAL_SHADOW_SLOTS, ShadowBuffer, ShadowConfig, ShadowUniformBuffer,
    compute_spot_light_view_proj,
};
use acacia_render::camera::{CameraClearMode, CurrentRenderCameraOutput};
use acacia_render::feature::RenderingPath;
use acacia_render::{
    CurrentPipelineWarmTarget, EnvironmentEffects, PassKind, PipelineWarmPass, PipelineWarmupError,
    engine::{NativeRenderFeature, RhiRenderGraph},
};
use acacia_render3d::{Camera3D, CameraLens, ProjectionType, SceneCameraBuffer, VolumetricMedium};
use acacia_rhi::{
    AttachmentOps, BufferDescriptor, BufferUsages, Extent3d, LoadOp, StoreOp, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::ShaderVariantCache;
use glam::{Mat4, UVec3, Vec3, Vec4};

use crate::atmosphere_apply::AtmosphereApplyPipelines;
use crate::{AcaciaVolumetricFeature, VolumetricConfig};

use super::{
    GpuGraphContext, add_f32_buffer_readback_pass, create_readback_buffer, post_shader_library, read_vec4_buffer,
};

const LIGHT_BUFFER_BYTES: usize = 16 + 256 * 112;

fn camera_output(effects: EnvironmentEffects) -> CurrentRenderCameraOutput {
    CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_sky: false,
        environment_effects: effects,
        pre_exposure: 1.0,
        capture: false,
        motion_vectors: false,
        jitters: false,
    }
}

fn warm_world_without_shaders(gpu: GpuDevice, effects: EnvironmentEffects, with_lights: bool) -> World {
    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(camera_output(effects));
    world.insert_resource(VolumetricMedium {
        density: 0.25,
        ..Default::default()
    });
    if with_lights {
        world.insert_resource(SceneLightBuffer(GpuBufferId::PLACEHOLDER));
    }
    world
}

fn warm_target(reads: Vec<String>) -> CurrentPipelineWarmTarget {
    CurrentPipelineWarmTarget {
        format: TextureFormat::Rgba16Float,
        sample_count: 1,
        passes: vec![PipelineWarmPass {
            name: "atmosphere_apply".into(),
            kind: PassKind::Render,
            reads,
            colors: vec![(TextureFormat::Rgba16Float, 1)],
            depth: Some((TextureFormat::Depth32Float, 1)),
        }],
    }
}

#[test]
fn volumetric_warm_pipelines_guards_and_atmosphere_apply() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let active_feature = AcaciaVolumetricFeature::with_config(VolumetricConfig {
        enabled: true,
        grid_size: UVec3::new(4, 4, 4),
    });

    // Active feature with FOG, lights, medium and non-zero grid enters warmup and
    // fails when baked shaders are absent.
    let no_shaders = warm_world_without_shaders(gpu.clone(), EnvironmentEffects::FOG, true);
    let err = active_feature
        .warm(&no_shaders, RenderingPath::Deferred)
        .expect_err("active fog warmup without shaders must report missing resource");
    assert!(matches!(err, PipelineWarmupError::MissingResource(_)));

    // Zero grid dimension short-circuits before touching shaders.
    let zero_grid = AcaciaVolumetricFeature::with_config(VolumetricConfig {
        enabled: true,
        grid_size: UVec3::new(0, 4, 4),
    });
    zero_grid
        .warm(&no_shaders, RenderingPath::Deferred)
        .expect("zero grid size must skip warmup cleanly");

    // Output without FOG short-circuits before touching shaders.
    let no_fog = warm_world_without_shaders(
        gpu.clone(),
        EnvironmentEffects::from_bits(0).expect("empty effects"),
        true,
    );
    active_feature
        .warm(&no_fog, RenderingPath::Deferred)
        .expect("output without FOG must skip warmup cleanly");

    // Missing SceneLightBuffer short-circuits before touching shaders.
    let no_lights = warm_world_without_shaders(gpu.clone(), EnvironmentEffects::FOG, false);
    active_feature
        .warm(&no_lights, RenderingPath::Deferred)
        .expect("missing SceneLightBuffer must skip warmup cleanly");

    // When atmosphere_apply reads volumetric_volume, volumetric warmup also warms it.
    let mut fog_warm_world = warm_world_without_shaders(gpu.clone(), EnvironmentEffects::FOG, true);
    fog_warm_world.insert_resource(SceneCameraBuffer(GpuBufferId::PLACEHOLDER));
    AtmosphereApplyPipelines::install(&mut fog_warm_world);
    fog_warm_world.insert_resource(ShaderVariantCache::new(post_shader_library()));
    fog_warm_world.insert_resource(warm_target(vec!["volumetric_volume".into()]));

    active_feature
        .warm(&fog_warm_world, RenderingPath::Deferred)
        .expect("volumetric warmup with fog-reading atmosphere_apply");
    let fog_cache = fog_warm_world
        .get_resource::<AtmosphereApplyPipelines>()
        .expect("atmosphere apply cache");
    assert_eq!(
        fog_cache.cache.lock().expect("cache lock").pipelines.len(),
        1,
        "atmosphere_apply reading volumetric_volume must be warmed"
    );

    // When atmosphere_apply does not read volumetric_volume, volumetric warmup skips it.
    let mut sky_only_world = warm_world_without_shaders(gpu, EnvironmentEffects::FOG, true);
    sky_only_world.insert_resource(SceneCameraBuffer(GpuBufferId::PLACEHOLDER));
    AtmosphereApplyPipelines::install(&mut sky_only_world);
    sky_only_world.insert_resource(ShaderVariantCache::new(post_shader_library()));
    sky_only_world.insert_resource(warm_target(vec![
        "atmosphere_aerial_luminance".into(),
        "atmosphere_aerial_transmittance".into(),
    ]));

    active_feature
        .warm(&sky_only_world, RenderingPath::Deferred)
        .expect("volumetric warmup with sky-only atmosphere_apply");
    let sky_cache = sky_only_world
        .get_resource::<AtmosphereApplyPipelines>()
        .expect("atmosphere apply cache");
    assert!(
        sky_cache.cache.lock().expect("cache lock").pipelines.is_empty(),
        "atmosphere_apply without volumetric_volume must not be warmed by volumetric"
    );
}

#[derive(Clone, Copy)]
struct PackedLight {
    position_range: [f32; 4],
    direction_type: [f32; 4],
    color_intensity: [f32; 4],
    spot_angles: [f32; 4],
    shape: [f32; 4],
    params: [u32; 4],
    extra: [u32; 4],
}

fn encode_light_buffer(light: PackedLight) -> Vec<u8> {
    let mut bytes = vec![0u8; LIGHT_BUFFER_BYTES];
    bytes[0..4].copy_from_slice(&1u32.to_le_bytes());
    let mut offset = 16usize;
    for vec in [
        light.position_range,
        light.direction_type,
        light.color_intensity,
        light.spot_angles,
        light.shape,
    ] {
        for value in vec {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            offset += 4;
        }
    }
    for value in light.params {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        offset += 4;
    }
    for value in light.extra {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        offset += 4;
    }
    bytes
}

fn encode_shadow_buffer(buffer: &ShadowBuffer) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(std::mem::size_of::<ShadowBuffer>());
    for mat in &buffer.light_vp {
        for col in mat {
            for value in col {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    for rect in &buffer.cascade_uv_rects {
        for value in rect {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    for depth in &buffer.split_depths {
        bytes.extend_from_slice(&depth.to_le_bytes());
    }
    bytes.extend_from_slice(&buffer.cascade_count.to_le_bytes());
    bytes.extend_from_slice(&buffer.local_shadow_count.to_le_bytes());
    bytes.extend_from_slice(&buffer.filter_mode.to_le_bytes());
    bytes.extend_from_slice(&buffer.use_cascade_array.to_le_bytes());
    for mat in &buffer.local_light_vp {
        for col in mat {
            for value in col {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    for rect in &buffer.local_uv_rects {
        for value in rect {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    for bias in &buffer.cascade_bias {
        for value in bias {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    for bias in &buffer.local_bias {
        for value in bias {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    assert_eq!(bytes.len(), std::mem::size_of::<ShadowBuffer>());
    bytes
}

#[derive(Clone, Copy)]
enum ShadowTextureKind {
    None,
    Atlas,
    Cascades,
    PointCubes,
    TwoPointCubes { cube0: f32, cube1: f32 },
    SpotArray,
}

fn clear_depth_layers_with(
    gpu: &GpuDevice,
    texture: &acacia_gpu::api::Texture,
    layers: u32,
    depth_for: impl Fn(u32) -> f32,
) {
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("post.gpu_test.clear_shadow_depth"),
    });
    for layer in 0..layers {
        let view = texture.create_view(&TextureViewDescriptor {
            label: Some("post.gpu_test.clear_shadow_layer".into()),
            dimension: Some(TextureViewDimension::D2),
            aspect: TextureAspect::DepthOnly,
            base_mip_level: 0,
            mip_level_count: Some(1),
            base_array_layer: layer,
            array_layer_count: Some(1),
            ..Default::default()
        });
        let _pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("clear_shadow_layer"),
            color_attachments: &[],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &view,
                depth_ops: Some(AttachmentOps {
                    load: LoadOp::Clear(depth_for(layer)),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
    }
    gpu.submit(encoder.finish()).expect("submit shadow depth clear");
}

fn clear_depth_layers(gpu: &GpuDevice, texture: &acacia_gpu::api::Texture, layers: u32, clear_depth: f32) {
    clear_depth_layers_with(gpu, texture, layers, |_| clear_depth);
}

fn scatter_inscatter_r(
    gpu: &GpuDevice,
    light: PackedLight,
    shadow_uniforms: &ShadowBuffer,
    shadow_kind: ShadowTextureKind,
) -> f32 {
    scatter_inscatter_r_at(gpu, light, shadow_uniforms, shadow_kind, 0.0, 1.0, 10.0)
}

fn scatter_inscatter_r_at(
    gpu: &GpuDevice,
    light: PackedLight,
    shadow_uniforms: &ShadowBuffer,
    shadow_kind: ShadowTextureKind,
    clear_depth: f32,
    near_clip: f32,
    far_clip: f32,
) -> f32 {
    let mut ctx = GpuGraphContext::new();
    let light_bytes = encode_light_buffer(light);
    let light_handle = ctx.buffers.create(
        gpu,
        &BufferDescriptor::new(light_bytes.len() as u64, BufferUsages::STORAGE | BufferUsages::COPY_DST)
            .with_label("post.gpu_test.vol_lights"),
    );
    gpu.write_buffer(ctx.buffers.get(light_handle).expect("light buffer"), 0, &light_bytes)
        .expect("upload light buffer");

    let shadow_bytes = encode_shadow_buffer(shadow_uniforms);
    let shadow_handle = ctx.buffers.create(
        gpu,
        &BufferDescriptor::new(
            shadow_bytes.len() as u64,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        )
        .with_label("post.gpu_test.vol_shadows"),
    );
    gpu.write_buffer(ctx.buffers.get(shadow_handle).expect("shadow buffer"), 0, &shadow_bytes)
        .expect("upload shadow buffer");

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let cam_entity = world.spawn();
    world.add_component(
        cam_entity,
        Camera3D::default()
            .with_projection_type(ProjectionType::Perspective)
            .with_aspect(1.0)
            .unwrap()
            .with_lens(
                CameraLens::default()
                    .with_field_of_view(std::f32::consts::FRAC_PI_2)
                    .with_near_clip(near_clip)
                    .with_far_clip(far_clip),
            )
            .unwrap(),
    );
    world.add_component(
        cam_entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::ZERO)
            .with_local_rotation(Quaternion::IDENTITY)
            .to_world(),
    );
    world.insert_resource(SceneLightBuffer(light_handle));
    world.insert_resource(ShadowUniformBuffer { buffer: shadow_handle });
    world.insert_resource(VolumetricMedium {
        density: 1.0,
        scattering: 1.0,
        absorption: 0.0,
        anisotropy: 0.0,
    });
    world.insert_resource(camera_output(EnvironmentEffects::FOG));
    world.insert_resource(ShaderVariantCache::new(post_shader_library()));

    let hdr = ctx.textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba16Float,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING,
        )
        .with_label("post.gpu_test.vol_hdr"),
    );
    let depth = ctx.textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Depth32Float,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        )
        .with_label("post.gpu_test.vol_depth"),
    );

    let mut graph = RhiRenderGraph::new(16, 16);
    graph.import_texture("hdr", hdr);
    graph.import_texture("depth", depth);

    match shadow_kind {
        ShadowTextureKind::None => {}
        ShadowTextureKind::Atlas => {
            let tex = ctx.textures.create(
                gpu,
                &TextureDescriptor::new(
                    Extent3d {
                        width: 4,
                        height: 4,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    TextureFormat::Depth32Float,
                    TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                )
                .with_label("post.gpu_test.shadow_atlas"),
            );
            clear_depth_layers(gpu, ctx.textures.texture(tex).expect("atlas texture"), 1, clear_depth);
            graph.import_texture("shadow_atlas", tex);
        }
        ShadowTextureKind::Cascades => {
            let tex = ctx.textures.create(
                gpu,
                &TextureDescriptor::new(
                    Extent3d {
                        width: 4,
                        height: 4,
                        depth_or_array_layers: 2,
                    },
                    TextureDimension::D2,
                    TextureFormat::Depth32Float,
                    TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                )
                .with_label("post.gpu_test.shadow_cascades"),
            );
            clear_depth_layers(
                gpu,
                ctx.textures.texture(tex).expect("cascades texture"),
                2,
                clear_depth,
            );
            graph.import_texture("shadow_cascades", tex);
        }
        ShadowTextureKind::PointCubes => {
            let tex = ctx.textures.create(
                gpu,
                &TextureDescriptor::new(
                    Extent3d {
                        width: 4,
                        height: 4,
                        depth_or_array_layers: 6,
                    },
                    TextureDimension::D2,
                    TextureFormat::Depth32Float,
                    TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                )
                .with_label("post.gpu_test.shadow_point_cubes"),
            );
            clear_depth_layers(
                gpu,
                ctx.textures.texture(tex).expect("point cubes texture"),
                6,
                clear_depth,
            );
            graph.import_texture("shadow_point_cubes", tex);
        }
        ShadowTextureKind::TwoPointCubes { cube0, cube1 } => {
            let tex = ctx.textures.create(
                gpu,
                &TextureDescriptor::new(
                    Extent3d {
                        width: 4,
                        height: 4,
                        depth_or_array_layers: 12,
                    },
                    TextureDimension::D2,
                    TextureFormat::Depth32Float,
                    TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                )
                .with_label("post.gpu_test.shadow_point_cubes"),
            );
            clear_depth_layers_with(
                gpu,
                ctx.textures.texture(tex).expect("point cubes texture"),
                12,
                |layer| if layer < 6 { cube0 } else { cube1 },
            );
            graph.import_texture("shadow_point_cubes", tex);
        }
        ShadowTextureKind::SpotArray => {
            let tex = ctx.textures.create(
                gpu,
                &TextureDescriptor::new(
                    Extent3d {
                        width: 4,
                        height: 4,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    TextureFormat::Depth32Float,
                    TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                )
                .with_label("post.gpu_test.shadow_spot_array"),
            );
            clear_depth_layers(
                gpu,
                ctx.textures.texture(tex).expect("spot array texture"),
                1,
                clear_depth,
            );
            graph.import_texture("shadow_spot_array", tex);
        }
    }

    let feature = AcaciaVolumetricFeature::with_config(VolumetricConfig {
        enabled: true,
        grid_size: UVec3::new(1, 1, 1),
    });
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);

    let readback = create_readback_buffer(gpu, "post.gpu_test.froxel_readback", 16);
    add_f32_buffer_readback_pass(&mut graph, "froxel_grid", std::sync::Arc::clone(&readback), 4);
    graph.set_output("hdr");

    ctx.execute(gpu, &mut graph, &world);
    let cells = read_vec4_buffer(gpu, &readback);
    cells[0][0]
}

// Real 10 m orthographic cascade matrix mapping the default 1x1x1 froxel center
// `(0, 0, +sqrt(10))` to clip `(0, 0, 0.5, 1)` so `cascade_depth_scale(vp) == 0.1`.
fn constant_depth_half_vp() -> [[f32; 4]; 4] {
    let froxel_z = 10.0_f32.sqrt();
    let z_scale = 0.1_f32;
    Mat4::from_cols(
        Vec4::new(0.1, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 0.1, 0.0, 0.0),
        Vec4::new(0.0, 0.0, z_scale, 0.0),
        Vec4::new(0.0, 0.0, 0.5 - froxel_z * z_scale, 1.0),
    )
    .to_cols_array_2d()
}

fn base_shadow_buffer(use_cascade_array: u32, bias: f32, local_shadow_count: u32) -> ShadowBuffer {
    let mut light_vp = [[[0.0; 4]; 4]; MAX_CASCADES];
    light_vp[0] = constant_depth_half_vp();
    let mut cascade_uv_rects = [[0.0; 4]; MAX_CASCADES];
    cascade_uv_rects[0] = [0.0, 0.0, 1.0, 1.0];
    ShadowBuffer {
        light_vp,
        cascade_uv_rects,
        split_depths: [100.0; MAX_CASCADES],
        cascade_count: 1,
        local_shadow_count,
        filter_mode: 0,
        use_cascade_array,
        local_light_vp: [[[0.0; 4]; 4]; MAX_LOCAL_SHADOW_SLOTS],
        local_uv_rects: [[0.0; 4]; MAX_LOCAL_SHADOW_SLOTS],
        cascade_bias: [[bias, 0.0, 0.0, 0.0]; MAX_CASCADES],
        local_bias: [[bias, 0.0, 0.0, 0.0]; MAX_LOCAL_SHADOW_SLOTS],
    }
}

#[test]
fn volumetric_scatter_shadow_enabled_tracks_each_shadow_source() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let directional = PackedLight {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [0.0, 0.0, -1.0, 0.0],
        color_intensity: [1.0, 1.0, 1.0, 100.0],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
        shape: [0.0; 4],
        params: [1, u32::MAX, 0, 0],
        extra: [u32::MAX, u32::MAX, u32::MAX, 1.0_f32.to_bits()],
    };
    let point = PackedLight {
        position_range: [0.0, 0.0, 0.0, 50.0],
        direction_type: [0.0, 0.0, -1.0, 1.0],
        color_intensity: [1.0, 1.0, 1.0, 500.0],
        spot_angles: [0.0, 0.0, 0.0, 6.0],
        shape: [0.0; 4],
        params: [1, u32::MAX, 0, 0],
        extra: [u32::MAX, u32::MAX, u32::MAX, 1.0_f32.to_bits()],
    };

    // Shadow uniforms without any imported shadow texture must keep shadow_enabled=0.
    // A large negative bias makes any accidental comparison fail regardless of fallback contents.
    let unshadowed = scatter_inscatter_r(
        &gpu,
        directional,
        &base_shadow_buffer(0, -10.0, 0),
        ShadowTextureKind::None,
    );
    assert!(
        unshadowed > 0.5,
        "missing shadow textures must disable shadow sampling (got {unshadowed})"
    );

    // Imported shadow_atlas alone must enable shadows and occlude directional light.
    let atlas_shadowed = scatter_inscatter_r(
        &gpu,
        directional,
        &base_shadow_buffer(0, 0.0, 0),
        ShadowTextureKind::Atlas,
    );
    assert!(
        atlas_shadowed < 0.01,
        "shadow_atlas must enable volumetric shadows (got {atlas_shadowed})"
    );

    // Imported shadow_cascades alone must enable shadows and occlude directional light.
    let cascade_shadowed = scatter_inscatter_r(
        &gpu,
        directional,
        &base_shadow_buffer(1, 0.0, 0),
        ShadowTextureKind::Cascades,
    );
    assert!(
        cascade_shadowed < 0.01,
        "shadow_cascades must enable volumetric shadows (got {cascade_shadowed})"
    );

    // Imported shadow_point_cubes alone must enable shadows and occlude the point light.
    let point_shadowed = scatter_inscatter_r(
        &gpu,
        point,
        &base_shadow_buffer(0, 0.0, 6),
        ShadowTextureKind::PointCubes,
    );
    assert!(
        point_shadowed < 0.01,
        "shadow_point_cubes must enable volumetric shadows (got {point_shadowed})"
    );
}

#[test]
fn volumetric_scatter_scales_light_contribution_by_volumetric_intensity() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let make_light = |volumetric_intensity: f32| PackedLight {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [0.0, 0.0, -1.0, 0.0],
        color_intensity: [1.0, 1.0, 1.0, 100.0],
        spot_angles: [0.0, 0.0, -1.0, 0.0],
        shape: [0.0; 4],
        params: [0, u32::MAX, 0, 0],
        extra: [u32::MAX, u32::MAX, u32::MAX, volumetric_intensity.to_bits()],
    };
    let shadows = base_shadow_buffer(0, 0.0, 0);
    let zero = scatter_inscatter_r(&gpu, make_light(0.0), &shadows, ShadowTextureKind::None);
    let unit = scatter_inscatter_r(&gpu, make_light(1.0), &shadows, ShadowTextureKind::None);
    let doubled = scatter_inscatter_r(&gpu, make_light(2.0), &shadows, ShadowTextureKind::None);

    assert!(
        zero < 1e-5,
        "volumetric_intensity=0 must produce no light inscatter (got {zero})"
    );
    assert!(unit > 0.5, "volumetric_intensity=1 must scatter light (got {unit})");
    assert!(
        (doubled - 2.0 * unit).abs() < 0.05 * unit,
        "volumetric_intensity=2 must double inscatter: unit={unit}, doubled={doubled}"
    );
}

#[test]
fn volumetric_scatter_reads_per_slot_shadow_bias() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let directional = PackedLight {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [0.0, 0.0, -1.0, 0.0],
        color_intensity: [1.0, 1.0, 1.0, 100.0],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
        shape: [0.0; 4],
        params: [1, u32::MAX, 0, 0],
        extra: [u32::MAX, u32::MAX, u32::MAX, 1.0_f32.to_bits()],
    };
    // Two cascades with opposite slot biases (in metres across the 10 m ortho depth range)
    // against cleared depth=0.0: cascade 0 has 0.0 m (shadowed) and cascade 1 has 10.0 m (unshadowed).
    let mut shadows = base_shadow_buffer(1, 0.0, 0);
    shadows.cascade_count = 2;
    shadows.light_vp[1] = constant_depth_half_vp();
    shadows.cascade_uv_rects[1] = [0.0, 0.0, 1.0, 1.0];
    shadows.cascade_bias[0] = [0.0, 0.0, 0.0, 0.0];
    shadows.cascade_bias[1] = [10.0, 0.0, 0.0, 0.0];

    shadows.split_depths = [100.0, 100.0, 100.0, 100.0];
    let slot0_shadowed = scatter_inscatter_r(&gpu, directional, &shadows, ShadowTextureKind::Cascades);
    assert!(
        slot0_shadowed < 0.01,
        "cascade 0 with depth bias 0.0 m must stay shadowed even while cascade 1 has 10.0 m (got {slot0_shadowed})"
    );

    shadows.split_depths = [0.0, 100.0, 100.0, 100.0];
    let slot1_lit = scatter_inscatter_r(&gpu, directional, &shadows, ShadowTextureKind::Cascades);
    assert!(
        slot1_lit > 0.5,
        "cascade 1 with depth bias 10.0 m must unshadow volumetric scatter (got {slot1_lit})"
    );

    // Swap the two slot biases and confirm the active cascade tracks its own slot.
    shadows.cascade_bias[0] = [10.0, 0.0, 0.0, 0.0];
    shadows.cascade_bias[1] = [0.0, 0.0, 0.0, 0.0];
    shadows.split_depths = [100.0, 100.0, 100.0, 100.0];
    let slot0_lit = scatter_inscatter_r(&gpu, directional, &shadows, ShadowTextureKind::Cascades);
    assert!(
        slot0_lit > 0.5,
        "cascade 0 with depth bias 10.0 m must unshadow volumetric scatter (got {slot0_lit})"
    );
    shadows.split_depths = [0.0, 100.0, 100.0, 100.0];
    let slot1_shadowed = scatter_inscatter_r(&gpu, directional, &shadows, ShadowTextureKind::Cascades);
    assert!(
        slot1_shadowed < 0.01,
        "cascade 1 with depth bias 0.0 m must stay shadowed (got {slot1_shadowed})"
    );
}

#[test]
fn volumetric_local_shadow_bias_is_in_metres_for_spot_and_point() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let range = 30.0_f32;
    let default_bias = ShadowConfig::default().depth_bias;
    let project_depth = |distance: f32| {
        let near = LOCAL_SHADOW_NEAR_PLANE;
        range * (1.0 - near / distance.max(near)) / (range - near)
    };

    // Single froxel cell center lies at sqrt(near * far) along -Z:
    // (4.0, 9.0) -> 6.0 m; (9.0, 16.0) -> 12.0 m.
    for (distance, near_clip, far_clip) in [(6.0_f32, 4.0_f32, 9.0_f32), (12.0_f32, 9.0_f32, 16.0_f32)] {
        let occluder_in_front = project_depth(distance - 0.05);
        let occluder_within_bias = project_depth(distance - 0.002);

        // Spot light at the origin pointing along +Z (where the identity Camera3D looks).
        let spot = PackedLight {
            position_range: [0.0, 0.0, 0.0, range],
            direction_type: [0.0, 0.0, 1.0, 2.0],
            color_intensity: [1.0, 1.0, 1.0, 5000.0],
            spot_angles: [0.5, 0.8, 0.0, 1.0],
            shape: [0.0; 4],
            params: [1, u32::MAX, 0, 0],
            extra: [u32::MAX, u32::MAX, u32::MAX, 1.0_f32.to_bits()],
        };
        let mut spot_shadows = base_shadow_buffer(0, default_bias, 1);
        spot_shadows.local_light_vp[0] =
            compute_spot_light_view_proj(Vec3::ZERO, Vec3::Z, std::f32::consts::FRAC_PI_4, range).to_cols_array_2d();
        spot_shadows.local_uv_rects[0] = [0.0, 0.0, 0.0, 0.0];

        let spot_shadowed = scatter_inscatter_r_at(
            &gpu,
            spot,
            &spot_shadows,
            ShadowTextureKind::SpotArray,
            occluder_in_front,
            near_clip,
            far_clip,
        );
        assert!(
            spot_shadowed < 0.01,
            "spot volumetric at {distance} m with default bias {default_bias} m must shadow behind an occluder \
             5 cm closer (got {spot_shadowed})"
        );
        let spot_lit = scatter_inscatter_r_at(
            &gpu,
            spot,
            &spot_shadows,
            ShadowTextureKind::SpotArray,
            occluder_within_bias,
            near_clip,
            far_clip,
        );
        assert!(
            spot_lit > 0.5,
            "spot volumetric at {distance} m with default bias {default_bias} m must stay lit for a depth only \
             2 mm closer (got {spot_lit})"
        );
        spot_shadows.local_bias[0][0] = 0.1;
        let spot_slot_override_lit = scatter_inscatter_r_at(
            &gpu,
            spot,
            &spot_shadows,
            ShadowTextureKind::SpotArray,
            occluder_in_front,
            near_clip,
            far_clip,
        );
        assert!(
            spot_slot_override_lit > 0.5,
            "spot volumetric at {distance} m with per-slot 10 cm bias must unshadow behind a 5 cm blocker \
             (got {spot_slot_override_lit})"
        );

        // Point light at the origin.
        let point = PackedLight {
            position_range: [0.0, 0.0, 0.0, range],
            direction_type: [0.0, 0.0, -1.0, 1.0],
            color_intensity: [1.0, 1.0, 1.0, 5000.0],
            spot_angles: [0.0, 0.0, 0.0, 6.0],
            shape: [0.0; 4],
            params: [1, u32::MAX, 0, 0],
            extra: [u32::MAX, u32::MAX, u32::MAX, 1.0_f32.to_bits()],
        };
        let mut point_shadows = base_shadow_buffer(0, default_bias, 6);
        let point_shadowed = scatter_inscatter_r_at(
            &gpu,
            point,
            &point_shadows,
            ShadowTextureKind::PointCubes,
            occluder_in_front,
            near_clip,
            far_clip,
        );
        assert!(
            point_shadowed < 0.01,
            "point volumetric at {distance} m with default bias {default_bias} m must shadow behind an occluder \
             5 cm closer (got {point_shadowed})"
        );
        let point_lit = scatter_inscatter_r_at(
            &gpu,
            point,
            &point_shadows,
            ShadowTextureKind::PointCubes,
            occluder_within_bias,
            near_clip,
            far_clip,
        );
        assert!(
            point_lit > 0.5,
            "point volumetric at {distance} m with default bias {default_bias} m must stay lit for a depth only \
             2 mm closer (got {point_lit})"
        );
        point_shadows.local_bias[0][0] = 0.1;
        let point_slot_override_lit = scatter_inscatter_r_at(
            &gpu,
            point,
            &point_shadows,
            ShadowTextureKind::PointCubes,
            occluder_in_front,
            near_clip,
            far_clip,
        );
        assert!(
            point_slot_override_lit > 0.5,
            "point volumetric at {distance} m with per-slot 10 cm bias must unshadow behind a 5 cm blocker \
             (got {point_slot_override_lit})"
        );
    }
}

#[test]
fn volumetric_directional_shadow_bias_is_in_metres_across_cascades() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let default_bias = ShadowConfig::default().depth_bias;
    let directional = PackedLight {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [0.0, 0.0, -1.0, 0.0],
        color_intensity: [1.0, 1.0, 1.0, 100.0],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
        shape: [0.0; 4],
        params: [1, u32::MAX, 0, 0],
        extra: [u32::MAX, u32::MAX, u32::MAX, 1.0_f32.to_bits()],
    };

    // Single froxel cell center sits at z = +6.0 (near = 4.0, far = 9.0 -> sqrt(36) = 6.0 m,
    // along +Z where the identity Camera3D looks).
    // Two cascades with vastly different orthographic depth ranges (20 m vs 400 m),
    // both mapping z = +6.0 to normalized depth 0.5.
    for (use_cascade_array, texture_kind) in [(0u32, ShadowTextureKind::Atlas), (1u32, ShadowTextureKind::Cascades)] {
        for depth_range in [20.0_f32, 400.0_f32] {
            let z_scale = 1.0 / depth_range;
            // Column-major matrix mapping world (x, y, z, 1) -> clip (0, 0, 0.5 + (z - 6.0) / depth_range, 1).
            // So vp[2].z = z_scale (length = z_scale) and at z = +6.0, ndc.z = 0.5.
            let vp = Mat4::from_cols(
                Vec4::ZERO,
                Vec4::ZERO,
                Vec4::new(0.0, 0.0, z_scale, 0.0),
                Vec4::new(0.0, 0.0, 0.5 - 6.0 * z_scale, 1.0),
            );
            let mut shadows = base_shadow_buffer(use_cascade_array, default_bias, 0);
            shadows.light_vp[0] = vp.to_cols_array_2d();

            // Occluder 5 cm closer along the light ray (normalized depth = 0.5 - 0.05 / depth_range).
            let occluder_5cm = 0.5 - 0.05 / depth_range;
            let occluder_2mm = 0.5 - 0.002 / depth_range;

            let shadowed = scatter_inscatter_r_at(&gpu, directional, &shadows, texture_kind, occluder_5cm, 4.0, 9.0);
            assert!(
                shadowed < 0.01,
                "use_cascade_array={use_cascade_array} depth_range={depth_range} m: default bias {default_bias} m \
                 must shadow behind a 5 cm closer occluder (got {shadowed})"
            );

            let lit = scatter_inscatter_r_at(&gpu, directional, &shadows, texture_kind, occluder_2mm, 4.0, 9.0);
            assert!(
                lit > 0.5,
                "use_cascade_array={use_cascade_array} depth_range={depth_range} m: default bias {default_bias} m \
                 must stay lit for a 2 mm closer occluder (got {lit})"
            );

            shadows.cascade_bias[0][0] = 0.1;
            let override_lit =
                scatter_inscatter_r_at(&gpu, directional, &shadows, texture_kind, occluder_5cm, 4.0, 9.0);
            assert!(
                override_lit > 0.5,
                "use_cascade_array={use_cascade_array} depth_range={depth_range} m: 10 cm per-slot bias \
                 must unshadow behind a 5 cm closer occluder (got {override_lit})"
            );
        }
    }
}

#[test]
fn volumetric_point_shadow_uses_packed_cube_index_after_four_face_area_emitter() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    // Four-face area emitter occupies slots 0..4 (cube 0); point light follows at slots 4..10 (cube 1).
    let point = PackedLight {
        position_range: [0.0, 0.0, 0.0, 50.0],
        direction_type: [0.0, 0.0, -1.0, 1.0],
        color_intensity: [1.0, 1.0, 1.0, 500.0],
        spot_angles: [0.0, 0.0, 4.0, 6.0],
        shape: [0.0; 4],
        params: [1, u32::MAX, 0, 0],
        extra: [u32::MAX, u32::MAX, u32::MAX, 1.0_f32.to_bits()],
    };
    let mut shadows = base_shadow_buffer(0, 0.0, 10);
    for slot in 0..4 {
        shadows.local_uv_rects[slot] = [0.0, 0.0, 0.0, 0.0];
    }
    for slot in 4..10 {
        shadows.local_uv_rects[slot] = [1.0, 0.0, 0.0, 0.0];
    }
    let shadowed = scatter_inscatter_r(
        &gpu,
        point,
        &shadows,
        ShadowTextureKind::TwoPointCubes { cube0: 1.0, cube1: 0.0 },
    );
    assert!(
        shadowed < 0.01,
        "point light at packed slot 4 (cube 1) must read cube 1 (depth 0.0), \
         not slot / 6 (cube 0, depth 1.0); got {shadowed}"
    );
    let lit = scatter_inscatter_r(
        &gpu,
        point,
        &shadows,
        ShadowTextureKind::TwoPointCubes { cube0: 0.0, cube1: 1.0 },
    );
    assert!(
        lit > 0.5,
        "point light at packed slot 4 (cube 1) must read cube 1 (depth 1.0), not cube 0 (depth 0.0); got {lit}"
    );
}
