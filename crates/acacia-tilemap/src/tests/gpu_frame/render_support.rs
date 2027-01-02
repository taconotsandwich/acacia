use crate::engine::tilemap2d::Tilemap2DHandles;
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_core::{AssetId, Color, FilterMode, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::{World, WorldTransform2D};
use acacia_gpu::api::{
    CommandEncoderDescriptor, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_loader::Handle;
use acacia_render2d::{
    Camera2D, PixelsPerUnit, RenderDraw2D, RenderPassTarget2D, ScreenSize, SpriteMaskInteraction,
    SpriteNormalMapBindings, SpriteRenderer, SpriteTargetSpace, ViewUniform, YSort, build_view_projection,
    collect_sprites, view_bind_group_layout,
};
use acacia_rhi::{
    AttachmentOps, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDataLayout,
    BufferUsages, ColorTargetState, ColorWrites, Extent3d, LoadOp, MultisampleState, PrimitiveState, PrimitiveTopology,
    ShaderStages, StoreOp, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};
use acacia_shader::{ShaderLibrary, ShaderVariantSet, VariantKey};
use bytemuck::{Pod, Zeroable, bytes_of};
use glam::{UVec2, Vec2};

use crate::frame_prep::prepare_tilemap_frame_system;
use crate::gpu_frame::{TilemapGpuPreparedFrame, upload_tilemap_gpu_frame_system};
use crate::render_contributor::{collect_tilemap_draws, record_tilemap_draw};
use crate::render_resources::TilemapRenderResources;
use crate::tile_data::{TileCell2D, TileData2D};
use crate::tilemap::{Tilemap2D, TilemapProjection};
use crate::tileset::TileDef2D;

const TARGET_SIZE: u32 = 64;

const SOLID_QUAD_WGSL: &str = r#"
struct ViewUniform {
    view_projection: mat4x4<f32>,
    pixel_snap: vec4<f32>,
};

struct QuadUniform {
    bounds: vec4<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var<uniform> quad: QuadUniform;

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> @builtin(position) vec4<f32> {
    var lut = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let corner = lut[vid];
    let world_pos = mix(quad.bounds.xy, quad.bounds.zw, corner);
    return view.view_projection * vec4<f32>(world_pos, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return quad.color;
}
"#;

const SOLID_QUAD_VARIANTS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "tilemap_test_solid_quad",
    root_path: "tilemap_test_solid_quad.wgsl",
    root_source: SOLID_QUAD_WGSL,
    includes: &[],
    define_sets: &[&[]],
}];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct QuadUniform {
    bounds: [f32; 4],
    color: [f32; 4],
}

fn shader_library() -> Arc<ShaderLibrary> {
    let backend = acacia_core::ShaderBackend::native_for_target_os(std::env::consts::OS);
    Arc::new(
        acacia_shader_aot::build_shader_library(
            &[
                ("acacia-tilemap", crate::TILEMAP_SHADER_VARIANTS),
                ("tilemap-test-quad", SOLID_QUAD_VARIANTS),
            ],
            &[backend],
        )
        .expect("build tilemap test shader library"),
    )
}

fn upload_rgba8_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
    format: TextureFormat,
    texels: &[u8],
) -> GpuTextureId {
    assert_eq!(texels.len(), (width * height * 4) as usize);
    let handle = textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            format,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("tilemap.gpu_test.texture"),
    );
    textures
        .write(
            gpu,
            handle,
            texels,
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .expect("write test texture");
    handle
}

fn loaded_handle<T: acacia_core::Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

fn create_view_bind_group(
    gpu: &GpuDevice,
    view_bgl: &acacia_gpu::api::BindGroupLayout,
    camera: &Camera2D,
    width: u32,
    height: u32,
) -> acacia_gpu::api::BindGroup {
    let vp = build_view_projection(
        camera,
        Vec2::ZERO,
        &ScreenSize::new(width, height),
        &acacia_render2d::Render2DSettings::from_ppu(PixelsPerUnit::new(1.0)),
    );
    let view_buf = gpu
        .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("tilemap.gpu_test.view"),
            contents: bytes_of(&ViewUniform::new(vp.to_cols_array_2d())),
            usage: BufferUsages::UNIFORM,
        })
        .expect("view buffer");
    gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("tilemap.gpu_test.view_bg"),
        layout: view_bgl,
        entries: &[acacia_gpu::api::BindGroupEntry {
            binding: 0,
            resource: view_buf.as_entire_binding(),
        }],
    })
    .expect("view bg")
}

fn create_color_target(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
    format: TextureFormat,
) -> GpuTextureId {
    textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            format,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("tilemap.gpu_test.target"),
    )
}

fn build_solid_quad(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    view_bgl: &acacia_gpu::api::BindGroupLayout,
    format: TextureFormat,
    sprite_draw: &acacia_render2d::CollectedSprite,
    color: [f32; 4],
) -> (acacia_gpu::api::RenderPipeline, acacia_gpu::api::BindGroup) {
    let quad_bgl = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("tilemap.gpu_test.quad_bgl"),
        )
        .expect("quad bgl");
    let quad_pkg = shaders
        .package(&VariantKey::new("tilemap_test_solid_quad", BTreeSet::new()))
        .expect("quad shader package");
    let quad_shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("tilemap.gpu_test.quad_shader"),
            package: quad_pkg,
        })
        .expect("quad shader");
    let quad_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("tilemap.gpu_test.quad_layout"),
            bind_group_layouts: &[Some(view_bgl), Some(&quad_bgl)],
            immediate_size: 0,
        })
        .expect("quad layout");
    let quad_pipeline = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("tilemap.gpu_test.quad_pipeline"),
            layout: Some(&quad_layout),
            vertex: VertexState {
                module: &quad_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &quad_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
        .expect("quad pipeline");
    let inst = &sprite_draw.instance;
    let w = inst.affine2_row0[0];
    let h = inst.affine2_row1[1];
    let tx = inst.affine2_row0[2];
    let ty = inst.affine2_row1[2];
    let px = f32::from(inst.pivot[0]) / f32::from(u16::MAX);
    let py = f32::from(inst.pivot[1]) / f32::from(u16::MAX);
    let quad_uniform = QuadUniform {
        bounds: [tx - px * w, ty - py * h, tx + (1.0 - px) * w, ty + (1.0 - py) * h],
        color,
    };
    let quad_buf = gpu
        .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("tilemap.gpu_test.quad_uniform"),
            contents: bytes_of(&quad_uniform),
            usage: BufferUsages::UNIFORM,
        })
        .expect("quad buffer");
    let quad_bg = gpu
        .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("tilemap.gpu_test.quad_bg"),
            layout: &quad_bgl,
            entries: &[acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: quad_buf.as_entire_binding(),
            }],
        })
        .expect("quad bg");
    (quad_pipeline, quad_bg)
}

fn render_ysort_scene(gpu: &GpuDevice, projection: TilemapProjection, origin: Vec2, cells: Vec<TileCell2D>) -> Vec<u8> {
    let shaders = shader_library();
    let format = TextureFormat::Rgba8UnormSrgb;
    let view_bgl = view_bind_group_layout(gpu).expect("view bgl");
    let resources =
        TilemapRenderResources::with_color_format(gpu, &shaders, format, &view_bgl).expect("tilemap resources");

    let mut textures = TextureStore::new();
    // 32x16 atlas: tile 0 [0..16] = blue (south), tile 1 [16..32] = red (north).
    let mut atlas_texels = Vec::with_capacity(32 * 16 * 4);
    for _y in 0..16 {
        for x in 0..32 {
            if x < 16 {
                atlas_texels.extend_from_slice(&[0, 0, 255, 255]);
            } else {
                atlas_texels.extend_from_slice(&[255, 0, 0, 255]);
            }
        }
    }
    let atlas_tex = upload_rgba8_texture(gpu, &mut textures, 32, 16, format, &atlas_texels);
    let tile_atlas = loaded_handle(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: Some(atlas_tex),
            width: 32,
            height: 16,
            filter_mode: FilterMode::Nearest,
            ..Default::default()
        },
    ));
    let tileset = loaded_handle(crate::engine::tilemap2d::new_tileset_2d(
        tile_atlas.clone(),
        UVec2::splat(16),
        vec![
            TileDef2D::from_rect(Rect::from_min_max(Vector2::new(0.0, 0.0), Vector2::new(16.0, 16.0))),
            TileDef2D::from_rect(Rect::from_min_max(Vector2::new(16.0, 0.0), Vector2::new(32.0, 16.0))),
        ],
    ));
    let sprite_asset = loaded_handle(acacia_render2d::engine::sprite_from_atlas(
        tile_atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::new(8.0, 24.0)),
        Vec2::splat(0.5),
        1.0,
    ));

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<YSort>("YSort");
    world.insert_resource(gpu.clone());
    world.insert_resource(ScreenSize::new(TARGET_SIZE, TARGET_SIZE));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(resources);
    world.insert_resource(textures);

    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(cam, WorldTransform2D::default());

    let tilemap_entity = world.spawn();
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(TileData2D::new(RectInt::new(Vector2Int::ZERO, Vector2Int::new(2, 2)), cells).expect("2x2 tilemap"))
        .with_projection(projection);
    world.add_component(tilemap_entity, tilemap);
    world.add_component(
        tilemap_entity,
        acacia_ecs::engine::world_transform_2d(origin, 0.0, Vec2::ONE),
    );
    world.add_component(tilemap_entity, YSort);

    let sprite_entity = world.spawn();
    world.add_component(
        sprite_entity,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite_asset).with_color(Color::GREEN),
    );
    world.add_component(
        sprite_entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(0.0, 2.0), 0.0, Vec2::ONE),
    );
    world.add_component(sprite_entity, YSort);

    prepare_tilemap_frame_system(&mut world);
    upload_tilemap_gpu_frame_system(&mut world);

    let mut tilemap_draws: Vec<RenderDraw2D> = Vec::new();
    collect_tilemap_draws(&world, &mut tilemap_draws);
    assert_eq!(tilemap_draws.len(), 2, "expected 2 non-empty depth slices");
    let collected_sprites = collect_sprites(&world);
    assert_eq!(collected_sprites.sprites.len(), 1);
    let sprite_draw = &collected_sprites.sprites[0];

    enum StreamItem {
        Tilemap(usize),
        Sprite,
    }
    let mut stream: Vec<(u128, StreamItem)> = tilemap_draws
        .iter()
        .map(|draw| (draw.sort_key, StreamItem::Tilemap(draw.item_index)))
        .collect();
    stream.push((sprite_draw.sort_key, StreamItem::Sprite));
    stream.sort_unstable_by_key(|(key, _)| *key);

    let view_bg = create_view_bind_group(gpu, &view_bgl, &Camera2D::default(), TARGET_SIZE, TARGET_SIZE);
    let (quad_pipeline, quad_bg) =
        build_solid_quad(gpu, &shaders, &view_bgl, format, sprite_draw, [0.0, 1.0, 0.0, 1.0]);
    let target_tex = create_color_target(
        gpu,
        &mut world.resource_mut::<TextureStore>(),
        TARGET_SIZE,
        TARGET_SIZE,
        format,
    );
    let target_desc = RenderPassTarget2D {
        color_format: format,
        sample_count: 1,
        space: SpriteTargetSpace::Display,
        lit: false,
        stencil_format: None,
        mask_interaction: SpriteMaskInteraction::None,
    };

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("tilemap.gpu_test.ysort_encoder"),
    });
    {
        let textures = world.resource::<TextureStore>();
        let resources = world.resource::<TilemapRenderResources>();
        let gpu_frame = world.resource::<TilemapGpuPreparedFrame>();
        let tilemap_pipeline = resources
            .pipeline_for(gpu, Some(&shaders), target_desc)
            .expect("tilemap pipeline");
        let target_view = textures.view(target_tex).expect("target view");
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("tilemap.gpu_test.ysort_pass"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: AttachmentOps {
                    load: LoadOp::Clear(acacia_rhi::Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        for (_, item) in stream {
            match item {
                StreamItem::Tilemap(draw_index) => {
                    record_tilemap_draw(
                        &mut pass,
                        &tilemap_pipeline,
                        &view_bg,
                        &gpu_frame.draws()[draw_index],
                        false,
                    );
                }
                StreamItem::Sprite => {
                    pass.set_pipeline(&quad_pipeline);
                    pass.set_bind_group(0, &view_bg, &[]);
                    pass.set_bind_group(1, &quad_bg, &[]);
                    pass.draw(0..6, 0..1);
                }
            }
        }
    }
    gpu.submit(encoder.finish()).expect("submit ysort pass");

    let textures = world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(target_tex).expect("target texture"),
        TARGET_SIZE,
        TARGET_SIZE,
    ))
}

pub(super) fn render_ysort_interleave_scene(gpu: &GpuDevice) -> Vec<u8> {
    render_ysort_scene(
        gpu,
        TilemapProjection::Orthogonal,
        Vec2::new(-16.0, -16.0),
        vec![
            TileCell2D::new(0),
            TileCell2D::new(0),
            TileCell2D::new(1),
            TileCell2D::new(1),
        ],
    )
}

pub(super) fn render_isometric_ysort_interleave_scene(gpu: &GpuDevice) -> Vec<u8> {
    render_ysort_scene(
        gpu,
        TilemapProjection::Isometric,
        Vec2::new(0.0, 8.0),
        vec![
            TileCell2D::new(1),
            TileCell2D::EMPTY,
            TileCell2D::EMPTY,
            TileCell2D::new(0),
        ],
    )
}

pub(super) fn render_filter_mode_comparison_scene(gpu: &GpuDevice) -> Vec<u8> {
    let width = 64u32;
    let height = 32u32;
    let shaders = shader_library();
    let format = TextureFormat::Rgba8UnormSrgb;
    let view_bgl = view_bind_group_layout(gpu).expect("view bgl");
    let resources =
        TilemapRenderResources::with_color_format(gpu, &shaders, format, &view_bgl).expect("tilemap resources");

    let mut textures = TextureStore::new();
    // 4x2 atlas: tile 0 [0..2, 0..2] has black left column and white right column;
    // adjacent region [2..4, 0..2] is solid green with no gutter.
    let texels: [u8; 4 * 2 * 4] = [
        0, 0, 0, 255, 255, 255, 255, 255, 0, 255, 0, 255, 0, 255, 0, 255, //
        0, 0, 0, 255, 255, 255, 255, 255, 0, 255, 0, 255, 0, 255, 0, 255,
    ];
    let shared_tex = upload_rgba8_texture(gpu, &mut textures, 4, 2, format, &texels);

    let make_tileset = |filter_mode: FilterMode| {
        let atlas = loaded_handle(acacia_render2d::engine::texture_atlas_from_data(
            acacia_render2d::engine::TextureAtlasData {
                gpu_texture: Some(shared_tex),
                width: 4,
                height: 2,
                filter_mode,
                ..Default::default()
            },
        ));
        loaded_handle(crate::engine::tilemap2d::new_tileset_2d(
            atlas,
            UVec2::splat(2),
            vec![TileDef2D::from_rect(Rect::from_min_max(
                Vector2::ZERO,
                Vector2::splat(2.0),
            ))],
        ))
    };

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(gpu.clone());
    world.insert_resource(ScreenSize::new(width, height));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(resources);
    world.insert_resource(textures);

    let camera_comp = Camera2D::default().with_zoom(8.0).expect("valid zoom");
    let cam = world.spawn();
    world.add_component(cam, camera_comp);
    world.add_component(cam, WorldTransform2D::default());

    for (x_origin, filter_mode) in [(-3.0, FilterMode::Linear), (1.0, FilterMode::Nearest)] {
        let entity = world.spawn();
        let tilemap = Tilemap2D::default()
            .with_tileset_handle(make_tileset(filter_mode))
            .with_tile_data_handle(Handle::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                    vec![TileCell2D::new(0)],
                )
                .expect("1x1 tilemap"),
            );
        world.add_component(entity, tilemap);
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_2d(Vec2::new(x_origin, -1.0), 0.0, Vec2::ONE),
        );
    }

    prepare_tilemap_frame_system(&mut world);
    upload_tilemap_gpu_frame_system(&mut world);

    let view_bg = create_view_bind_group(gpu, &view_bgl, &camera_comp, width, height);
    let target_tex = create_color_target(gpu, &mut world.resource_mut::<TextureStore>(), width, height, format);
    let target_desc = RenderPassTarget2D {
        color_format: format,
        sample_count: 1,
        space: SpriteTargetSpace::Display,
        lit: false,
        stencil_format: None,
        mask_interaction: SpriteMaskInteraction::None,
    };

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("tilemap.gpu_test.filter_encoder"),
    });
    {
        let textures = world.resource::<TextureStore>();
        let resources = world.resource::<TilemapRenderResources>();
        let gpu_frame = world.resource::<TilemapGpuPreparedFrame>();
        assert_eq!(gpu_frame.draws().len(), 2, "two tilemaps in same frame");
        let pipeline = resources
            .pipeline_for(gpu, Some(&shaders), target_desc)
            .expect("tilemap pipeline");
        let target_view = textures.view(target_tex).expect("target view");
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("tilemap.gpu_test.filter_pass"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: AttachmentOps {
                    load: LoadOp::Clear(acacia_rhi::Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        for draw in gpu_frame.draws() {
            record_tilemap_draw(&mut pass, &pipeline, &view_bg, draw, false);
        }
    }
    gpu.submit(encoder.finish()).expect("submit filter pass");

    let textures = world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(target_tex).expect("target texture"),
        width,
        height,
    ))
}

pub(super) fn render_lit_normals_scene(
    gpu: &GpuDevice,
    cells: Vec<TileCell2D>,
    normal_texel: Option<[u8; 4]>,
) -> Vec<[f32; 3]> {
    let width = 64u32;
    let height = 16u32;
    let cell_count = cells.len() as i32;
    let shaders = shader_library();
    let color_format = TextureFormat::Rgba8Unorm;
    let view_bgl = view_bind_group_layout(gpu).expect("view bgl");
    let resources =
        TilemapRenderResources::with_color_format(gpu, &shaders, color_format, &view_bgl).expect("tilemap resources");

    let mut textures = TextureStore::new();
    let albedo_tex = upload_rgba8_texture(
        gpu,
        &mut textures,
        8,
        8,
        TextureFormat::Rgba8UnormSrgb,
        &[255u8; 8 * 8 * 4],
    );
    let atlas = loaded_handle(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: Some(albedo_tex),
            width: 8,
            height: 8,
            filter_mode: FilterMode::Nearest,
            ..Default::default()
        },
    ));
    let mut ts = crate::engine::tilemap2d::new_tileset_2d(
        atlas,
        UVec2::splat(8),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::splat(8.0),
        ))],
    );

    let mut normal_bindings = SpriteNormalMapBindings::new();
    if let Some(texel) = normal_texel {
        let normal_id = AssetId::new();
        let normal_gpu = upload_rgba8_texture(gpu, &mut textures, 8, 8, TextureFormat::Rgba8Unorm, &texel.repeat(64));
        normal_bindings.insert(normal_id, normal_gpu);
        crate::engine::tilemap2d::tileset_2d_set_normal_atlas(&mut ts, Some(Handle::new(normal_id)));
    }
    let tileset = loaded_handle(ts);

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(gpu.clone());
    world.insert_resource(ScreenSize::new(width, height));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(resources);
    world.insert_resource(textures);
    world.insert_resource(normal_bindings);

    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(cam, WorldTransform2D::default());

    let tilemap_entity = world.spawn();
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(RectInt::new(Vector2Int::ZERO, Vector2Int::new(cell_count, 1)), cells)
                .expect("row tilemap"),
        );
    world.add_component(tilemap_entity, tilemap);
    world.add_component(
        tilemap_entity,
        acacia_ecs::engine::world_transform_2d(Vec2::new(-(cell_count as f32) * 4.0, -4.0), 0.0, Vec2::ONE),
    );

    prepare_tilemap_frame_system(&mut world);
    upload_tilemap_gpu_frame_system(&mut world);

    let view_bg = create_view_bind_group(gpu, &view_bgl, &Camera2D::default(), width, height);
    let (color_target, normal_target) = {
        let mut textures = world.resource_mut::<TextureStore>();
        (
            create_color_target(gpu, &mut textures, width, height, color_format),
            create_color_target(gpu, &mut textures, width, height, acacia_render2d::SPRITE_NORMAL_FORMAT),
        )
    };
    let target_desc = RenderPassTarget2D {
        color_format,
        sample_count: 1,
        space: SpriteTargetSpace::Linear,
        lit: true,
        stencil_format: None,
        mask_interaction: SpriteMaskInteraction::None,
    };

    let bytes_per_row = width * 8;
    let readback_size = u64::from(bytes_per_row * height);
    let staging = gpu
        .create_buffer(&acacia_rhi::BufferDescriptor::labeled(
            "tilemap.gpu_test.normal_readback",
            readback_size,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .expect("normal readback buffer");

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("tilemap.gpu_test.lit_encoder"),
    });
    {
        let textures = world.resource::<TextureStore>();
        let resources = world.resource::<TilemapRenderResources>();
        let gpu_frame = world.resource::<TilemapGpuPreparedFrame>();
        assert_eq!(gpu_frame.draws().len(), 1);
        let pipeline = resources
            .pipeline_for(gpu, Some(&shaders), target_desc)
            .expect("lit tilemap pipeline");
        let color_view = textures.view(color_target).expect("color view");
        let normal_view = textures.view(normal_target).expect("normal view");
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("tilemap.gpu_test.lit_pass"),
            color_attachments: &[
                Some(RenderPassColorAttachment {
                    view: color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: AttachmentOps {
                        load: LoadOp::Clear(acacia_rhi::Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                }),
                Some(RenderPassColorAttachment {
                    view: normal_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: AttachmentOps {
                        load: LoadOp::Clear(acacia_rhi::Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                }),
            ],
            ..Default::default()
        });
        record_tilemap_draw(&mut pass, &pipeline, &view_bg, &gpu_frame.draws()[0], true);
    }
    {
        let textures = world.resource::<TextureStore>();
        encoder.copy_texture_to_buffer(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: textures.texture(normal_target).expect("normal target"),
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            acacia_gpu::api::TexelCopyBufferInfo {
                buffer: &staging,
                layout: BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }
    gpu.submit(encoder.finish()).expect("submit lit pass");

    let raw = pollster::block_on(gpu.read_buffer(&staging, 0..readback_size, None)).expect("read normal buffer");
    let start_px = (width - (cell_count as u32) * 8) / 2;
    (0..cell_count as u32)
        .map(|i| {
            let px = start_px + i * 8 + 4;
            let py = height / 2;
            let off = ((py * width + px) * 8) as usize;
            [
                f16_to_f32(u16::from_le_bytes([raw[off], raw[off + 1]])),
                f16_to_f32(u16::from_le_bytes([raw[off + 2], raw[off + 3]])),
                f16_to_f32(u16::from_le_bytes([raw[off + 4], raw[off + 5]])),
            ]
        })
        .collect()
}

fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits >> 15) << 31;
    let exp = u32::from((bits >> 10) & 0x1F);
    let frac = u32::from(bits & 0x03FF);
    let f32_bits = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            let mut shift = 0u32;
            let mut m = frac;
            while (m & 0x0400) == 0 {
                m <<= 1;
                shift += 1;
            }
            sign | ((127 - 14 - shift) << 23) | ((m & 0x03FF) << 13)
        }
    } else if exp == 31 {
        sign | 0x7F80_0000 | (frac << 13)
    } else {
        sign | ((exp + (127 - 15)) << 23) | (frac << 13)
    };
    f32::from_bits(f32_bits)
}
