use std::collections::HashMap;
use std::sync::Arc;

use acacia_animation2d::renderer::{
    SkeletonGpuFrame2D, SkeletonPreparedFrame2D, SkeletonRenderResources2D, SkeletonTextureCache2D,
    prepare_skeleton_frame_system, prepare_skeleton_render_resources_system, upload_skeleton_gpu_frame_system,
};
use acacia_animation2d::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, ClippingAttachment2D, MeshAttachment2D, RegionAttachment2D,
    ResolvedAttachment2D, SKELETON2D_FORMAT_VERSION, Skeleton2D, SkeletonCounts2D, SkeletonPose2D, Skin2D,
    SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D, VertexVertices2D,
};
use acacia_animation2d::{AnimationPlugin2D, Animator2D, SkeletonRenderPlugin2D, SkeletonRenderer};
use acacia_app::{App, FrameExecution, SortOrder};
use acacia_core::engine::{TextureRefParts, ToScript, texture_ref_from_parts};
use acacia_core::{Asset, AssetId, Color, NodePose2D, Rect, SkinInfluence, SkinInfluences, Vector2};
use acacia_ecs::Phase;
use acacia_ecs::transform2d::WorldTransform2D;
#[cfg(feature = "acacia-lighting2d")]
use acacia_gpu::{BindGroupStore, BufferStore};
use acacia_gpu::{BufferPool, GpuDevice, GpuTextureId, RuntimeTextureRegistry, TexturePool, TextureStore};
#[cfg(feature = "acacia-lighting2d")]
use acacia_light2d::{AmbientLight, LightPlugin2D};
use acacia_loader::Handle;
use acacia_render::{
    AcaciaRenderer, CameraClearMode, FrameTarget, FrameTargetKind, RenderTargetSettings, ScreenSize,
    engine::RhiRenderGraph,
};
use acacia_render2d::{
    Camera2D, Camera2DJobsPlugin, PixelsPerUnit, RenderPlugin2D, Sprite, SpriteAlphaEncoding, SpriteAtlasTextures,
    SpriteNormalMapBindings, SpritePlugin, SpriteRenderResources, SpriteRenderer, TextureAtlas,
    engine::sprite_renderer_from_handle,
};
use acacia_rhi::TextureFormat;
use acacia_shader::{ShaderVariantCache, ShaderVariantSet};
use acacia_shader_aot::build_shader_library;
use acacia_shader_groups::CrateRegistry;
use acacia_shader_test_support::{SIZE, loaded, shader_backend, texture};
use glam::Vec2;
use uuid::Uuid;

const SKELETON2D_REGISTRIES: &[(&str, &[ShaderVariantSet])] = &[
    (
        "acacia-render2d",
        acacia_render2d::pipeline::shader_variants::RENDER2D_SHADER_VARIANTS,
    ),
    (
        "acacia-animation2d",
        acacia_animation2d::shaders::SKELETON2D_SHADER_VARIANTS,
    ),
    ("acacia-render", &[acacia_render::shader_registry::KEYED_SORT_VARIANTS]),
];

fn loaded_id<T: Asset>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::<T>::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

fn hydrate_sprites(entries: &[acacia_animation2d::skeleton::ResolvedSkinEntry2D], sprites: &HashMap<AssetId, Sprite>) {
    for entry in entries {
        match &entry.attachment {
            ResolvedAttachment2D::Region {
                sprite,
                sequence_frames,
                ..
            }
            | ResolvedAttachment2D::Mesh {
                sprite,
                sequence_frames,
                ..
            } => {
                if sprite.get().is_none()
                    && let Some(data) = sprites.get(&sprite.id())
                {
                    let _ = acacia_loader::engine::handle_set_loading(sprite);
                    let _ = acacia_loader::engine::handle_set_loaded(sprite, data.clone());
                }
                for frame in sequence_frames {
                    if frame.get().is_none()
                        && let Some(data) = sprites.get(&frame.id())
                    {
                        let _ = acacia_loader::engine::handle_set_loading(frame);
                        let _ = acacia_loader::engine::handle_set_loaded(frame, data.clone());
                    }
                }
            }
            _ => {}
        }
    }
}

fn write_rgba_pixels(
    gpu: &GpuDevice,
    textures: &TextureStore,
    tex_id: GpuTextureId,
    width: u32,
    height: u32,
    data: &[u8],
) {
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(tex_id).unwrap(),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        data,
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        acacia_rhi::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
}

fn make_quadrant_rgba(tl: [u8; 4], tr: [u8; 4], bl: [u8; 4], br: [u8; 4]) -> Vec<u8> {
    let mut data = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let half = SIZE / 2;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = match (x < half, y < half) {
                (true, true) => tl,
                (false, true) => tr,
                (true, false) => bl,
                (false, false) => br,
            };
            data.extend_from_slice(&px);
        }
    }
    data
}

fn make_atlas_from_rgba(
    app: &mut App,
    gpu: &GpuDevice,
    rgba: &[u8],
    alpha_mode: SpriteAlphaEncoding,
) -> Handle<TextureAtlas> {
    let atlas_tex = {
        let mut textures = app.world.resource_mut::<TextureStore>();
        texture(gpu, &mut textures, TextureFormat::Rgba8UnormSrgb)
    };
    {
        let textures = app.world.resource::<TextureStore>();
        write_rgba_pixels(gpu, &textures, atlas_tex, SIZE, SIZE, rgba);
    }
    loaded(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: Some(atlas_tex),
            width: SIZE,
            height: SIZE,
            alpha_mode,
            ..Default::default()
        },
    ))
}

fn skeleton_2d_app(gpu: &GpuDevice, extra_registries: &[CrateRegistry], format: TextureFormat) -> (App, GpuTextureId) {
    let mut all_registries: Vec<CrateRegistry> = SKELETON2D_REGISTRIES.to_vec();
    all_registries.extend_from_slice(extra_registries);
    if !all_registries.iter().any(|(_, sets)| {
        sets.iter()
            .any(|set| set.name == acacia_render::keyed_sort::KEYED_SORT_SHADER)
    }) {
        all_registries.push(("acacia-render", acacia_render::shader_registry::VARIANT_SETS));
    }
    let shaders = Arc::new(build_shader_library(&all_registries, &[shader_backend(gpu)]).unwrap());
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(TextureStore::new());
    app.add_resource(RuntimeTextureRegistry::new());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_resource(RenderTargetSettings::default());
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    app.add_resource(PixelsPerUnit::new(1.0));

    let output = texture(gpu, &mut app.world.resource_mut::<TextureStore>(), format);
    app.add_resource(RhiRenderGraph::new(SIZE, SIZE));
    app.add_resource(acacia_gpu::BufferStore::new());
    app.add_resource(BufferPool::new());
    app.add_resource(TexturePool::new());
    app.world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        output,
        SIZE,
        SIZE,
        format,
    ));

    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(AnimationPlugin2D);
    app.add_plugin(SkeletonRenderPlugin2D);
    app.add_plugin(Camera2DJobsPlugin);
    app.add_exclusive_system(Phase::Render, acacia_render::render_pipeline_system);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
    (app, output)
}

fn spawn_camera_2d(app: &mut App, background: acacia_core::Color, pos: Vector2) {
    let cam = app.world.spawn();
    app.world.add_component(
        cam,
        Camera2D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(background),
    );
    app.world.add_component(
        cam,
        acacia_ecs::Transform2D::identity().with_local_position(pos).to_world(),
    );
}

fn render_pixels(app: &mut App, gpu: &GpuDevice, output: GpuTextureId) -> Vec<u8> {
    app.run_frame(FrameExecution::RenderOnly);
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn srgb_f32_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb_to_linear_ch(u: u8) -> f32 {
    srgb_f32_to_linear(f32::from(u) / 255.0)
}

fn linear_to_srgb_ch(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

fn stored_skin_2d(name: &str, skeleton: AssetId, entries: Vec<StoredSkinEntry2D>) -> StoredSkin2D {
    StoredSkin2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: name.into(),
        skeleton,
        bones: Vec::new(),
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        entries,
    }
}

fn stored_skeleton_2d(
    name: &str,
    bones: Vec<BoneData2D>,
    slots: Vec<SlotData2D>,
    entries: Vec<StoredSkinEntry2D>,
) -> StoredSkeleton2D {
    StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: name.into(),
        bones,
        slots,
        default_skin: stored_skin_2d("default", AssetId::NIL, entries),
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    }
}

fn single_region_skeleton(
    sprite_id: AssetId,
    sprite: &Sprite,
    size: Vec2,
    slot_color: Color,
    slot_dark: Option<Color>,
    blend_mode: SlotBlendMode,
    clip_right_half: Option<f32>,
) -> Handle<Skeleton2D> {
    let bones = vec![BoneData2D {
        name: "root".into(),
        parent: None,
        length: 0.0,
        setup: BonePose2D::IDENTITY,
        inherit: BoneInheritMode::Normal,
        skin_required: false,
    }];
    let mut slots = Vec::new();
    let mut entries = Vec::new();
    if let Some(extent) = clip_right_half {
        slots.push(SlotData2D {
            name: "clip".into(),
            bone: 0,
            attachment: Some("mask".into()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        });
        entries.push(StoredSkinEntry2D {
            slot: 0,
            name: "mask".into(),
            attachment: Attachment2D::Clipping(ClippingAttachment2D {
                end_slot: Some(1),
                vertices: VertexVertices2D::Local(vec![
                    Vector2::new(0.0, -extent),
                    Vector2::new(extent, -extent),
                    Vector2::new(extent, extent),
                    Vector2::new(0.0, extent),
                ]),
            }),
        });
    }
    let region_slot = slots.len() as u16;
    slots.push(SlotData2D {
        name: "region".into(),
        bone: 0,
        attachment: Some("quad".into()),
        color: slot_color,
        dark_color: slot_dark,
        blend_mode,
    });
    entries.push(StoredSkinEntry2D {
        slot: region_slot,
        name: "quad".into(),
        attachment: Attachment2D::Region(RegionAttachment2D {
            sprite: sprite_id,
            offset: Vector2::ZERO,
            rotation: 0.0,
            scale: Vector2::ONE,
            size: size.to_script(),
            color: Color::WHITE,
            sequence_frames: Vec::new(),
        }),
    });
    let stored = stored_skeleton_2d("single", bones, slots, entries);
    let skel = acacia_animation2d::engine::skeleton_from_stored(stored).unwrap();
    let map = HashMap::from([(sprite_id, sprite.clone())]);
    hydrate_sprites(
        acacia_animation2d::engine::skin_entries(acacia_animation2d::engine::skeleton_default_skin(&skel)),
        &map,
    );
    loaded_id(AssetId::new(), skel)
}

#[test]
fn skeleton_region_matches_sprite_pixels_and_supports_override_clipping_tints_and_blend() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    // 1. Exact pixel-by-pixel parity between SpriteRenderer and SkeletonRenderer Region attachment
    //    using a sub-region of a 4-quadrant 64x64 atlas.
    let quad_rgba = make_quadrant_rgba(
        [200, 40, 60, 255],
        [40, 180, 80, 255],
        [50, 90, 220, 255],
        [220, 160, 40, 255],
    );

    let sprite_pixels = {
        let (mut app, output) = skeleton_2d_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        spawn_camera_2d(&mut app, acacia_core::Color::BLACK, Vector2::ZERO);
        let atlas = make_atlas_from_rgba(&mut app, &gpu, &quad_rgba, SpriteAlphaEncoding::Premultiplied);
        let sp =
            acacia_render2d::engine::sprite_from_atlas(atlas, Rect::new(32.0, 32.0, 16.0, 16.0), Vec2::splat(0.5), 1.0);
        let e = app.world.spawn();
        app.world.add_component(e, sprite_renderer_from_handle(loaded(sp)));
        app.world.add_component(
            e,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(-8.0, 4.0))
                .to_world(),
        );
        render_pixels(&mut app, &gpu, output)
    };

    let (mut skel_app, skel_output) = skeleton_2d_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
    spawn_camera_2d(&mut skel_app, acacia_core::Color::BLACK, Vector2::ZERO);
    let atlas = make_atlas_from_rgba(&mut skel_app, &gpu, &quad_rgba, SpriteAlphaEncoding::Premultiplied);
    let sp =
        acacia_render2d::engine::sprite_from_atlas(atlas, Rect::new(32.0, 32.0, 16.0, 16.0), Vec2::splat(0.5), 1.0);
    let sp_id = AssetId::from_uuid(Uuid::from_u128(0x5501));
    let skel_handle = single_region_skeleton(
        sp_id,
        &sp,
        Vec2::splat(16.0),
        Color::WHITE,
        None,
        SlotBlendMode::Normal,
        None,
    );
    let skel_entity = skel_app.world.spawn();
    let mut anim = acacia_animation2d::engine::animator_2d_new(skel_handle.clone());
    *acacia_animation2d::engine::animator_2d_pose_mut(&mut anim) = SkeletonPose2D::new(&skel_handle.get().unwrap());
    skel_app.world.add_component(skel_entity, anim);
    skel_app.world.add_component(skel_entity, SkeletonRenderer::default());
    skel_app.world.add_component(
        skel_entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(-8.0, 4.0))
            .to_world(),
    );
    let skeleton_pixels = render_pixels(&mut skel_app, &gpu, skel_output);
    assert_eq!(
        skeleton_pixels, sprite_pixels,
        "SkeletonRenderer Region attachment must cover the same pixels and colour as SpriteRenderer"
    );

    // Recoloured atlas page via texture_override: bottom-right quadrant becomes Cyan [30, 210, 210, 255]
    // while top-left is Magenta [210, 30, 210, 255]; sub-region UVs must sample Cyan, not Magenta.
    let recoloured_rgba = make_quadrant_rgba(
        [210, 30, 210, 255],
        [40, 40, 40, 255],
        [40, 40, 40, 255],
        [30, 210, 210, 255],
    );
    let runtime_handle = {
        let mut registry = skel_app.world.resource_mut::<RuntimeTextureRegistry>();
        let h = registry
            .create(
                SIZE,
                SIZE,
                acacia_gpu::TextureFormat::Rgba8UnormSrgb,
                &acacia_rhi::GraphicsLimits::default(),
            )
            .unwrap();
        assert!(registry.set_pixels(h, &recoloured_rgba));
        h
    };
    let override_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(runtime_handle.value()));
    skel_app
        .world
        .get_component_mut::<SkeletonRenderer>(skel_entity)
        .unwrap()
        .set_texture_override(override_ref);
    let override_pixels = render_pixels(&mut skel_app, &gpu, skel_output);
    // Entity spans screen [16..32, 20..36]. Both top-left interior (18, 22) and center (24, 28)
    // must sample the bottom-right Cyan quadrant [30, 210, 210, 255] rather than top-left Magenta.
    for (px_x, px_y) in [(18u32, 22u32), (24u32, 28u32)] {
        let idx = ((px_y * SIZE + px_x) * 4) as usize;
        assert_eq!(
            &override_pixels[idx..idx + 4],
            &[30, 210, 210, 255],
            "recoloured atlas texture_override at ({px_x}, {px_y}) must preserve sprite region UVs and sample Cyan"
        );
    }

    // 2. Clipping polygon leaves outside pixels untouched.
    {
        let (mut app, output) = skeleton_2d_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        spawn_camera_2d(&mut app, acacia_core::Color::BLACK, Vector2::ZERO);
        let solid = [240u8, 80, 40, 255].repeat((SIZE * SIZE) as usize);
        let atl = make_atlas_from_rgba(&mut app, &gpu, &solid, SpriteAlphaEncoding::Premultiplied);
        let sp =
            acacia_render2d::engine::sprite_from_atlas(atl, Rect::new(0.0, 0.0, 20.0, 20.0), Vec2::splat(0.5), 1.0);
        let sp_id = AssetId::from_uuid(Uuid::from_u128(0x5502));
        // Region spans [-10, 10] x [-10, 10]; clip mask keeps only right half [0, 10] x [-10, 10].
        let clipped_skel = single_region_skeleton(
            sp_id,
            &sp,
            Vec2::splat(20.0),
            Color::WHITE,
            None,
            SlotBlendMode::Normal,
            Some(10.0),
        );
        let e = app.world.spawn();
        let mut a = acacia_animation2d::engine::animator_2d_new(clipped_skel.clone());
        *acacia_animation2d::engine::animator_2d_pose_mut(&mut a) = SkeletonPose2D::new(&clipped_skel.get().unwrap());
        app.world.add_component(e, a);
        app.world.add_component(e, SkeletonRenderer::default());
        app.world.add_component(e, WorldTransform2D::default());

        let px = render_pixels(&mut app, &gpu, output);
        let inside = ((32 * SIZE + 37) * 4) as usize; // world (+5, 0)
        let outside = ((32 * SIZE + 27) * 4) as usize; // world (-5, 0)
        assert_eq!(&px[inside..inside + 4], &[240, 80, 40, 255]);
        assert_eq!(
            &px[outside..outside + 4],
            &[0, 0, 0, 255],
            "clipped skeleton attachment must leave pixels outside the clip polygon untouched"
        );
    }

    // 3. Two-color dark tint + non-normal blend mode (Additive) produce computed linear->sRGB colours.
    {
        let (mut app, output) = skeleton_2d_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        spawn_camera_2d(&mut app, acacia_core::Color::BLACK, Vector2::ZERO);

        // Background sprite on the right half at (12, 0) with sRGB [100, 80, 60, 255].
        let bg_rgba = [100u8, 80, 60, 255].repeat((SIZE * SIZE) as usize);
        let bg_atl = make_atlas_from_rgba(&mut app, &gpu, &bg_rgba, SpriteAlphaEncoding::Premultiplied);
        let bg_sp = loaded(acacia_render2d::engine::sprite_from_atlas(
            bg_atl,
            Rect::new(0.0, 0.0, 20.0, 20.0),
            Vec2::splat(0.5),
            1.0,
        ));
        let bg_e = app.world.spawn();
        let backdrop = sprite_renderer_from_handle(bg_sp).with_sort_order(SortOrder::new(-2));
        app.world.add_component(bg_e, backdrop);
        app.world.add_component(
            bg_e,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(12.0, 0.0))
                .to_world(),
        );

        // Left skeleton at (-12, 0): texel [100, 180, 50, 255], sRGB light=(0.5, 0.5, 1.0), dark=(0.4, 0.2, 0.0).
        let tex_src = [100u8, 180, 50, 255];
        let tint_atl = make_atlas_from_rgba(
            &mut app,
            &gpu,
            &tex_src.repeat((SIZE * SIZE) as usize),
            SpriteAlphaEncoding::Premultiplied,
        );
        let tint_sp = acacia_render2d::engine::sprite_from_atlas(
            tint_atl,
            Rect::new(0.0, 0.0, 16.0, 16.0),
            Vec2::splat(0.5),
            1.0,
        );
        let tint_id = AssetId::from_uuid(Uuid::from_u128(0x5503));
        let light_c = Color::new(0.5, 0.5, 1.0, 1.0);
        let dark_c = Color::new(0.4, 0.2, 0.0, 1.0);
        let dark_skel = single_region_skeleton(
            tint_id,
            &tint_sp,
            Vec2::splat(16.0),
            light_c,
            Some(dark_c),
            SlotBlendMode::Normal,
            None,
        );
        let e_dark = app.world.spawn();
        let mut a_dark = acacia_animation2d::engine::animator_2d_new(dark_skel.clone());
        *acacia_animation2d::engine::animator_2d_pose_mut(&mut a_dark) = SkeletonPose2D::new(&dark_skel.get().unwrap());
        app.world.add_component(e_dark, a_dark);
        app.world.add_component(e_dark, SkeletonRenderer::default());
        app.world.add_component(
            e_dark,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(-12.0, 0.0))
                .to_world(),
        );

        // Right skeleton at (+12, 0): Additive blend texel [120, 90, 40, 255] over background [100, 80, 60, 255].
        let add_src = [120u8, 90, 40, 255];
        let add_atl = make_atlas_from_rgba(
            &mut app,
            &gpu,
            &add_src.repeat((SIZE * SIZE) as usize),
            SpriteAlphaEncoding::Premultiplied,
        );
        let add_sp =
            acacia_render2d::engine::sprite_from_atlas(add_atl, Rect::new(0.0, 0.0, 16.0, 16.0), Vec2::splat(0.5), 1.0);
        let add_id = AssetId::from_uuid(Uuid::from_u128(0x5504));
        let add_skel = single_region_skeleton(
            add_id,
            &add_sp,
            Vec2::splat(16.0),
            Color::WHITE,
            None,
            SlotBlendMode::Additive,
            None,
        );
        let e_add = app.world.spawn();
        let mut a_add = acacia_animation2d::engine::animator_2d_new(add_skel.clone());
        *acacia_animation2d::engine::animator_2d_pose_mut(&mut a_add) = SkeletonPose2D::new(&add_skel.get().unwrap());
        app.world.add_component(e_add, a_add);
        app.world
            .add_component(e_add, SkeletonRenderer::default().with_sort_order(SortOrder::new(2)));
        app.world.add_component(
            e_add,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(12.0, 0.0))
                .to_world(),
        );

        let px = render_pixels(&mut app, &gpu, output);
        let light_lin = [
            srgb_f32_to_linear(light_c.r()),
            srgb_f32_to_linear(light_c.g()),
            srgb_f32_to_linear(light_c.b()),
        ];
        let dark_lin = [
            srgb_f32_to_linear(dark_c.r()),
            srgb_f32_to_linear(dark_c.g()),
            srgb_f32_to_linear(dark_c.b()),
        ];
        let expected_dark = [
            linear_to_srgb_ch(
                srgb_to_linear_ch(tex_src[0]) * light_lin[0] + (1.0 - srgb_to_linear_ch(tex_src[0])) * dark_lin[0],
            ),
            linear_to_srgb_ch(
                srgb_to_linear_ch(tex_src[1]) * light_lin[1] + (1.0 - srgb_to_linear_ch(tex_src[1])) * dark_lin[1],
            ),
            linear_to_srgb_ch(
                srgb_to_linear_ch(tex_src[2]) * light_lin[2] + (1.0 - srgb_to_linear_ch(tex_src[2])) * dark_lin[2],
            ),
            255,
        ];
        let expected_add = [
            linear_to_srgb_ch(srgb_to_linear_ch(100) + srgb_to_linear_ch(add_src[0])),
            linear_to_srgb_ch(srgb_to_linear_ch(80) + srgb_to_linear_ch(add_src[1])),
            linear_to_srgb_ch(srgb_to_linear_ch(60) + srgb_to_linear_ch(add_src[2])),
            255,
        ];
        let left_px = ((32 * SIZE + 20) * 4) as usize; // world (-12, 0)
        let right_px = ((32 * SIZE + 44) * 4) as usize; // world (+12, 0)
        for ch in 0..4 {
            assert!(
                px[left_px + ch].abs_diff(expected_dark[ch]) <= 2,
                "dark-tinted channel {ch}: got {:?}, expected {expected_dark:?}",
                &px[left_px..left_px + 4]
            );
            assert!(
                px[right_px + ch].abs_diff(expected_add[ch]) <= 2,
                "additive channel {ch}: got {:?}, expected {expected_add:?}",
                &px[right_px..right_px + 4]
            );
        }
    }
}

#[cfg(feature = "acacia-lighting2d")]
#[test]
fn lit_skeleton_renders_cleanly_between_sprites_before_and_after_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let registries: Vec<CrateRegistry> = SKELETON2D_REGISTRIES
        .iter()
        .copied()
        .chain([("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS)])
        .collect();
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());

    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(TextureStore::new());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_resource(RenderTargetSettings::default());
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    app.add_resource(PixelsPerUnit::new(1.0));
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());

    let output = texture(
        &gpu,
        &mut app.world.resource_mut::<TextureStore>(),
        TextureFormat::Rgba8UnormSrgb,
    );
    app.add_resource(RhiRenderGraph::new(SIZE, SIZE));
    app.add_resource(BufferPool::new());
    app.add_resource(TexturePool::new());
    app.world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        output,
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    ));

    app.add_plugin(LightPlugin2D);
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(AnimationPlugin2D);
    app.add_plugin(SkeletonRenderPlugin2D);
    app.add_plugin(Camera2DJobsPlugin);
    app.add_exclusive_system(Phase::Render, acacia_render::render_pipeline_system);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();

    spawn_camera_2d(&mut app, acacia_core::Color::BLACK, Vector2::ZERO);

    let light = app.world.spawn();
    app.world
        .add_component(light, AmbientLight::default().with_intensity(0.5).unwrap());

    let grey_rgba = [128u8, 128, 128, 255].repeat((SIZE * SIZE) as usize);
    let grey_atl = make_atlas_from_rgba(&mut app, &gpu, &grey_rgba, SpriteAlphaEncoding::Premultiplied);
    let grey_sp =
        acacia_render2d::engine::sprite_from_atlas(grey_atl, Rect::new(0.0, 0.0, 12.0, 12.0), Vec2::splat(0.5), 1.0);
    let grey_handle = loaded(grey_sp.clone());

    // Sprite BEFORE skeleton (SortOrder(-5)) at world (-18, 0) -> screen (14, 32).
    let before = app.world.spawn();
    app.world.add_component(
        before,
        sprite_renderer_from_handle(grey_handle.clone()).with_sort_order(SortOrder::new(-5)),
    );
    app.world.add_component(
        before,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(-18.0, 0.0))
            .to_world(),
    );

    // Skeleton in the middle (SortOrder(0)) at world (0, 0) -> screen (32, 32).
    let skel_sp_id = AssetId::from_uuid(Uuid::from_u128(0x5505));
    let lit_skel = single_region_skeleton(
        skel_sp_id,
        &grey_sp,
        Vec2::splat(12.0),
        Color::WHITE,
        None,
        SlotBlendMode::Normal,
        None,
    );
    let mid = app.world.spawn();
    let mut anim = acacia_animation2d::engine::animator_2d_new(lit_skel.clone());
    *acacia_animation2d::engine::animator_2d_pose_mut(&mut anim) = SkeletonPose2D::new(&lit_skel.get().unwrap());
    app.world.add_component(mid, anim);
    app.world
        .add_component(mid, SkeletonRenderer::default().with_sort_order(SortOrder::new(0)));
    app.world.add_component(mid, WorldTransform2D::default());

    // Sprite AFTER skeleton (SortOrder(5)) at world (+18, 0) -> screen (50, 32).
    let after = app.world.spawn();
    app.world.add_component(
        after,
        sprite_renderer_from_handle(grey_handle).with_sort_order(SortOrder::new(5)),
    );
    app.world.add_component(
        after,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(18.0, 0.0))
            .to_world(),
    );

    let px = render_pixels(&mut app, &gpu, output);
    let want_v = linear_to_srgb_ch(srgb_to_linear_ch(128) * 0.5);
    let want = [want_v, want_v, want_v, 255];

    for (label, x) in [
        ("sprite before", 14u32),
        ("lit skeleton", 32u32),
        ("sprite after", 50u32),
    ] {
        let start = ((32 * SIZE + x) * 4) as usize;
        let got = &px[start..start + 4];
        assert!(
            got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1),
            "{label} at ({x}, 32): got {got:?}, want {want:?}"
        );
    }
}

fn build_30_attachment_skeleton_and_skin(sprite_id: AssetId, sprite: &Sprite) -> (Handle<Skeleton2D>, Handle<Skin2D>) {
    let bones = vec![
        BoneData2D {
            name: "root".into(),
            parent: None,
            length: 0.0,
            setup: BonePose2D::IDENTITY,
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        },
        BoneData2D {
            name: "tip".into(),
            parent: Some(0),
            length: 8.0,
            setup: BonePose2D::new(
                NodePose2D::new(Vector2::new(8.0, 0.0), 0.0, Vector2::ONE),
                Vector2::ZERO,
            ),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        },
    ];
    // 30 slots per skeleton: 2 Clipping masks + 4 weighted Meshes + 24 Regions = 30 attachments.
    let mut slots = Vec::with_capacity(30);
    let mut default_entries = Vec::with_capacity(20);
    let mut skin_entries = Vec::with_capacity(10);

    let influences = SkinInfluences::new(
        vec![1, 1, 1, 1],
        vec![
            SkinInfluence::new(0, 1.0),
            SkinInfluence::new(0, 1.0),
            SkinInfluence::new(1, 1.0),
            SkinInfluence::new(1, 1.0),
        ],
    )
    .unwrap();

    for i in 0..30u16 {
        let slot_name = format!("slot_{i}");
        let att_name = format!("att_{i}");
        slots.push(SlotData2D {
            name: slot_name,
            bone: i % 2,
            attachment: Some(att_name.clone()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        });

        let attachment = if i == 0 || i == 15 {
            Attachment2D::Clipping(ClippingAttachment2D {
                end_slot: Some(i + 4),
                vertices: VertexVertices2D::Local(vec![
                    Vector2::new(-16.0, -16.0),
                    Vector2::new(16.0, -16.0),
                    Vector2::new(16.0, 16.0),
                    Vector2::new(-16.0, 16.0),
                ]),
            })
        } else if i % 7 == 0 {
            Attachment2D::Mesh(MeshAttachment2D {
                sprite: sprite_id,
                uvs: vec![
                    Vector2::new(0.0, 1.0),
                    Vector2::new(1.0, 1.0),
                    Vector2::new(1.0, 0.0),
                    Vector2::new(0.0, 0.0),
                ],
                vertices: VertexVertices2D::Weighted {
                    influences: influences.clone(),
                    bind_positions: vec![
                        Vector2::new(-4.0, -4.0),
                        Vector2::new(4.0, -4.0),
                        Vector2::new(4.0, 4.0),
                        Vector2::new(-4.0, 4.0),
                    ],
                },
                indices: vec![0, 1, 2, 0, 2, 3],
                hull_vertex_count: 4,
                color: Color::WHITE,
                parent_mesh: None,
                deform_inherit: false,
                sequence_frames: Vec::new(),
            })
        } else {
            Attachment2D::Region(RegionAttachment2D {
                sprite: sprite_id,
                offset: Vector2::new((i as f32) * 0.25, 0.0),
                rotation: 0.0,
                scale: Vector2::ONE,
                size: Vector2::new(8.0, 8.0),
                color: Color::WHITE,
                sequence_frames: Vec::new(),
            })
        };

        let entry = StoredSkinEntry2D {
            slot: i,
            name: att_name,
            attachment,
        };
        if i < 20 {
            default_entries.push(entry);
        } else {
            skin_entries.push(entry);
        }
    }

    let skel_id = AssetId::from_uuid(Uuid::from_u128(0x7701));
    let skin_id = AssetId::from_uuid(Uuid::from_u128(0x7702));
    let stored_skel = stored_skeleton_2d("bench_hero", bones, slots, default_entries);
    let stored_skin = stored_skin_2d("armor", skel_id, skin_entries);

    let skel = acacia_animation2d::engine::skeleton_from_stored(stored_skel).unwrap();
    let counts = SkeletonCounts2D {
        bones: 2,
        slots: 30,
        ik_constraints: 0,
        transform_constraints: 0,
        path_constraints: 0,
        physics_constraints: 0,
    };
    let skin = acacia_animation2d::engine::skin_from_stored(&stored_skin, Some(counts)).unwrap();
    let map = HashMap::from([(sprite_id, sprite.clone())]);
    hydrate_sprites(
        acacia_animation2d::engine::skin_entries(acacia_animation2d::engine::skeleton_default_skin(&skel)),
        &map,
    );
    hydrate_sprites(acacia_animation2d::engine::skin_entries(&skin), &map);
    (loaded_id(skel_id, skel), loaded_id(skin_id, skin))
}

#[test]
fn skeleton_gpu_buffers_and_texture_scans_reuse_steady_state_and_cull_offscreen() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let shaders = Arc::new(build_shader_library(SKELETON2D_REGISTRIES, &[shader_backend(&gpu)]).unwrap());
    let mut textures = TextureStore::new();
    let sprite_res = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures).unwrap();
    let skel_res = SkeletonRenderResources2D::new(&gpu, &mut textures, &sprite_res).unwrap();
    let atlas_tex = texture(&gpu, &mut textures, TextureFormat::Rgba8UnormSrgb);

    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Animator2D>("Animator2D");
    world.register_component::<SkeletonRenderer>("SkeletonRenderer");
    world.register_component::<WorldTransform2D>("WorldTransform2D");

    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(ShaderVariantCache::new(shaders));
    world.insert_resource(RenderTargetSettings::default());
    world.insert_resource(sprite_res);
    world.insert_resource(skel_res);
    world.insert_resource(SpriteAtlasTextures::new());
    world.insert_resource(SpriteNormalMapBindings::new());
    world.insert_resource(ScreenSize::new(640, 360));
    world.insert_resource(PixelsPerUnit::new(1.0));

    let atlas = loaded(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: Some(atlas_tex),
            width: SIZE,
            height: SIZE,
            ..Default::default()
        },
    ));
    let sprite_id = AssetId::from_uuid(Uuid::from_u128(0x8800));
    let sprite =
        acacia_render2d::engine::sprite_from_atlas(atlas, Rect::new(0.0, 0.0, 32.0, 32.0), Vec2::splat(0.5), 1.0);
    let (skel_handle, skin_handle) = build_30_attachment_skeleton_and_skin(sprite_id, &sprite);
    let skel_arc = skel_handle.get().unwrap();
    let skin_arc = skin_handle.get().unwrap();

    let cam_entity = world.spawn();
    world.add_component(cam_entity, Camera2D::default());
    world.add_component(cam_entity, WorldTransform2D::default());

    for i in 0..10u32 {
        let e = world.spawn();
        let mut anim = acacia_animation2d::engine::animator_2d_new(skel_handle.clone());
        acacia_animation2d::engine::animator_2d_set_skin(&mut anim, skin_handle.clone());
        let mut pose = SkeletonPose2D::new(&skel_arc);
        pose.refresh_skin_activity(&skel_arc, Some(&skin_arc), None);
        pose.evaluate_world_transforms(&skel_arc);
        *acacia_animation2d::engine::animator_2d_pose_mut(&mut anim) = pose;
        world.add_component(e, anim);
        world.add_component(e, SkeletonRenderer::default());
        world.add_component(
            e,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new((i as f32 - 5.0) * 16.0, 0.0))
                .to_world(),
        );
    }

    let step = |world: &mut acacia_ecs::World| {
        prepare_skeleton_render_resources_system(world);
        prepare_skeleton_frame_system(world);
        upload_skeleton_gpu_frame_system(world);
    };

    // Frame 1 (on screen): 1 scan of skeleton (20) + 1 scan of skin (10) = 30; 1 buffer alloc + 1 upload.
    step(&mut world);
    assert_eq!(
        world.resource::<SkeletonTextureCache2D>().last_frame_attachment_scans(),
        30
    );
    assert_eq!(world.resource::<SkeletonGpuFrame2D>().vertex_buffer_reallocations(), 1);
    assert_eq!(world.resource::<SkeletonGpuFrame2D>().index_buffer_reallocations(), 1);
    assert_eq!(world.resource::<SkeletonGpuFrame2D>().vertex_uploads(), 1);
    assert_eq!(world.resource::<SkeletonPreparedFrame2D>().drawn_attachments, 280);
    assert_eq!(world.resource::<SkeletonPreparedFrame2D>().culled_attachments, 0);

    // Frames 2..=4 (on screen): 0 texture scans, 0 buffer reallocations, in-place write_buffer uploads.
    for expected_uploads in 2..=4 {
        step(&mut world);
        assert_eq!(
            world.resource::<SkeletonTextureCache2D>().last_frame_attachment_scans(),
            0
        );
        assert_eq!(world.resource::<SkeletonTextureCache2D>().total_attachment_scans(), 30);
        assert_eq!(world.resource::<SkeletonGpuFrame2D>().vertex_buffer_reallocations(), 1);
        assert_eq!(world.resource::<SkeletonGpuFrame2D>().index_buffer_reallocations(), 1);
        assert_eq!(
            world.resource::<SkeletonGpuFrame2D>().vertex_uploads(),
            expected_uploads
        );
    }

    // Frame 5 (off screen): all 280 drawable attachments culled, 0 uploads, buffers retained.
    *world.get_component_mut::<WorldTransform2D>(cam_entity).unwrap() =
        acacia_ecs::engine::world_transform_2d(Vec2::new(20_000.0, 20_000.0), 0.0, Vec2::ONE);
    step(&mut world);
    assert_eq!(world.resource::<SkeletonPreparedFrame2D>().drawn_attachments, 0);
    assert_eq!(world.resource::<SkeletonPreparedFrame2D>().culled_attachments, 280);
    assert!(world.resource::<SkeletonPreparedFrame2D>().vertices.is_empty());
    assert!(world.resource::<SkeletonGpuFrame2D>().draws.is_empty());
    assert_eq!(world.resource::<SkeletonGpuFrame2D>().vertex_uploads(), 4);
    assert!(world.resource::<SkeletonGpuFrame2D>().vertex_buffer.is_some());

    // Frame 6 (back on screen): retained buffers reused with 0 reallocations!
    *world.get_component_mut::<WorldTransform2D>(cam_entity).unwrap() = WorldTransform2D::default();
    step(&mut world);
    assert_eq!(world.resource::<SkeletonGpuFrame2D>().vertex_buffer_reallocations(), 1);
    assert_eq!(world.resource::<SkeletonGpuFrame2D>().index_buffer_reallocations(), 1);
    assert_eq!(world.resource::<SkeletonGpuFrame2D>().vertex_uploads(), 5);
}

mod grouped;
