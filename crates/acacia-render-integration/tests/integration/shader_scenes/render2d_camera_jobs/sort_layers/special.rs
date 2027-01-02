//! Additional real-GPU `target_sort_layers` pixel tests: custom sprite
//! material layers, additive premultiplied zero-alpha texels
//! (sprites and skeletons), and polygon / sliced / tiled sprites.

use std::sync::Arc;

use acacia_app::{App, SortLayer, SortOrder};
use acacia_core::{Asset, AssetId, AssetRef, Color, CompareFunction, Rect, Vector2};
use acacia_ecs::Transform2D;
use acacia_gpu::GpuDevice;
use acacia_loader::{AssetServer, DevelopmentCatalog, Handle};
use acacia_render::engine::{MaterialInstanceData, material_instance_from_data};
use acacia_render::material::{
    MATERIAL_SHADER_SCHEMA, MaterialBlendMode, MaterialCullMode, MaterialInstance, MaterialInstanceLoader,
    MaterialPass, MaterialPassTag, MaterialShader, MaterialShaderLoader, MaterialShaderRender,
};
use acacia_render2d::{SpriteAlphaEncoding, SpriteDrawMode, SpriteMesh};
use acacia_rhi::{ShaderStages, TextureFormat};
use acacia_shader::{Shader, ShaderLibrary, ShaderLoader, ShaderVariantCache};
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};
use acacia_shader_test_support::{SIZE, loaded, shader_backend};
use glam::{Vec2, Vec4};

use super::super::super::render2d_frame::atlas;
use super::{GREY, atlas_from_rgba_with_mode, build_lit_app, pixel, spawn_rect_sprite, step_and_read};

const CUSTOM_PASSTHROUGH_SPRITE_WGSL: &str = r#"
#import "@acacia/render2d/sprite_material.wgsl"

@vertex
fn vs_sprite(input: AcaciaSpriteVertexInput) -> AcaciaSpriteVertexOutput {
    return acacia_sprite_vertex(input);
}

@fragment
fn fs_sprite(input: AcaciaSpriteVertexOutput) -> @location(0) vec4<f32> {
    let texel = acacia_sprite_sample_straight(input, input.uv);
    return acacia_sprite_output(input, vec4<f32>(texel.rgb, texel.a));
}
"#;

fn install_custom_sprite_material(app: &mut App, gpu: &GpuDevice) -> Handle<MaterialInstance> {
    let source = ProjectShaderSource {
        library_key: "project://custom_sort_layer_sprite".to_string(),
        virtual_path: "assets/shaders/custom_sort_layer_sprite.wgsl".to_string(),
        source: CUSTOM_PASSTHROUGH_SPRITE_WGSL.to_string(),
        surface: None,
    };
    let (project_lib, built) = build_player_shader_library(
        &[],
        std::slice::from_ref(&source),
        &[],
        &[shader_backend(gpu)],
        None,
        &|| false,
    )
    .expect("compile custom sprite material shader");
    let merged = {
        let shaders = app.world.resource::<ShaderVariantCache>();
        ShaderLibrary::from_packages(
            shaders
                .library()
                .iter()
                .chain(project_lib.iter())
                .map(|(k, v)| (k.clone(), v.clone())),
        )
        .expect("merge project sprite shader into shader library")
    };
    app.world.insert_resource(ShaderVariantCache::new(Arc::new(merged)));

    let wgsl_asset = built.into_iter().find_map(|entry| entry.asset).expect("shader asset");
    let wgsl_id = AssetId::new();
    let shader_id = AssetId::new();
    let instance_id = AssetId::new();

    let material_shader = MaterialShader {
        schema: MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::new(wgsl_id),
        abi_digest: [1; 32],
        interface_digest: [2; 32],
        descriptor_digest: [3; 32],
        uniform_size: 0,
        uniform_visibility: ShaderStages::FRAGMENT,
        properties: Vec::new(),
        samplers: Vec::new(),
        render: MaterialShaderRender::Passes {
            passes: vec![MaterialPass {
                name: "sprite".to_string(),
                tag: MaterialPassTag::SPRITE,
                vertex_entry: "vs_sprite".to_string(),
                fragment_entry: Some("fs_sprite".to_string()),
                cull: MaterialCullMode::None,
                front_face: Default::default(),
                depth_compare: CompareFunction::LessEqual,
                depth_write: false,
                blend: MaterialBlendMode::Alpha,
            }],
        },
    };
    let instance = material_instance_from_data(MaterialInstanceData {
        shader: AssetRef::new(shader_id),
        shader_descriptor_digest: material_shader.descriptor_digest,
        value_digest: [7; 32],
        uniform_words: Vec::new(),
        textures: Vec::new(),
        surface: None,
    });

    let mut server = app.world.resource_mut::<AssetServer>();
    server.register_loader(ShaderLoader);
    server.register_loader(MaterialShaderLoader);
    server.register_loader(MaterialInstanceLoader);

    let mut catalog = DevelopmentCatalog::new();
    catalog.register(wgsl_id, Shader::TYPE_NAME, "custom_sprite.wgsl", None);
    catalog.register(
        shader_id,
        MaterialShader::TYPE_NAME,
        "custom_sprite.shader.acaciadata",
        None,
    );
    catalog.register(
        instance_id,
        MaterialInstance::TYPE_NAME,
        "custom_sprite.mat.acaciadata",
        None,
    );
    server.add_catalog(catalog);

    let shader_bytes = acacia_shader::engine::encode_shader(&wgsl_asset).unwrap();
    let mat_shader_bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&material_shader).unwrap())
        .expect("encode MaterialShader");
    let inst_bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(&instance).unwrap())
        .expect("encode MaterialInstance");

    let h_wgsl = server.load_from_bytes::<Shader>(wgsl_id, &shader_bytes);
    let h_shader = server.load_from_bytes::<MaterialShader>(shader_id, &mat_shader_bytes);
    server.process_dependencies();
    let h_inst = server.load_from_bytes::<MaterialInstance>(instance_id, &inst_bytes);
    server.process_dependencies();
    assert!(h_wgsl.get().is_some() && h_shader.get().is_some() && h_inst.get().is_some());
    h_inst
}

/// A custom sprite shader that returns only a color is lit on the sprite's own
/// sort layer and by lights that weigh the normal, as a flat sprite is. Where
/// it draws nothing, what is beneath keeps its layer.
#[test]
fn a_custom_sprite_material_is_lit_on_its_own_layer_as_a_flat_sprite() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The upper half has a color and no alpha, as straight alpha images do
    // around a figure.
    let rgba: Vec<u8> = (0..SIZE * SIZE)
        .flat_map(|index| [GREY, GREY, GREY, if index / SIZE < SIZE / 2 { 0 } else { 255 }])
        .collect();

    let render = |spawn_light: &dyn Fn(&mut App)| {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let mat_handle = install_custom_sprite_material(&mut app, &gpu);
        let grey_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);

        // Left half: a sprite on layer 3. Right half: empty background.
        spawn_rect_sprite(
            &mut app,
            grey_atlas,
            Vec2::new(32.0, SIZE as f32),
            Vec2::new(-16.0, 0.0),
            SortLayer::new(3),
            Color::WHITE,
        );

        // A sprite with the custom shader over all of it, on layer 7.
        let custom_atlas = atlas_from_rgba_with_mode(&mut app, &gpu, &rgba, SpriteAlphaEncoding::Straight);
        let custom_sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
            custom_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
            Vec2::splat(0.5),
            1.0,
        ));
        let custom = app.world.spawn();
        let tf = Transform2D::identity();
        let mut renderer = acacia_render2d::engine::sprite_renderer_from_handle(custom_sprite)
            .with_sort_layer(SortLayer::new(7))
            .with_sort_order(SortOrder::new(10));
        acacia_render2d::engine::apply_set_material(&mut renderer, Some(mat_handle));
        app.world.add_component(custom, renderer);
        app.world.add_component(custom, tf);
        app.world.add_component(custom, tf.to_world());
        spawn_light(&mut app);
        let picture = step_and_read(&mut app, &gpu, output);
        // Over the layer-3 sprite and over the background: where the custom
        // sprite is empty, then where it draws.
        [(16, 16), (48, 16), (16, 48), (48, 48)].map(|(x, y)| pixel(&picture, x, y)[0] > 80)
    };
    let ambient = |target_layer: u8| {
        render(&|app| {
            let light = app.world.spawn();
            app.world.add_component(
                light,
                acacia_light2d::AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(target_layer)]),
            );
        })
    };

    assert_eq!(ambient(7), [false, false, true, true], "its own layer");
    assert_eq!(ambient(3), [true, false, false, false], "the layer beneath it");
    assert_eq!(ambient(0), [false; 4], "the background's layer");

    let directional = render(&|app| {
        let light = app.world.spawn();
        app.world
            .add_component(light, acacia_light2d::DirectionalLight2D::default());
        app.world.add_component(light, Transform2D::identity());
        app.world.add_component(light, Transform2D::identity().to_world());
    });
    assert_eq!(directional, [true, false, true, true], "a light that weighs the normal");
}

/// Premultiplied additive glow texels (`alpha == 0, rgb > 0`) must NOT be
/// discarded in lit sprites, while genuinely empty (`alpha == 0, rgb == 0`)
/// and straight-alpha (`alpha == 0`) margins are still discarded so lower
/// layers stay intact.
#[test]
fn additive_premultiplied_zero_alpha_sprite_texel_is_not_discarded() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    // Left half empty (0, 0, 0, 0), right half premultiplied additive red glow (200, 0, 0, 0).
    let mut glow_rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for _y in 0..SIZE {
        for x in 0..SIZE {
            if x < SIZE / 2 {
                glow_rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                glow_rgba.extend_from_slice(&[200, 0, 0, 0]);
            }
        }
    }

    // 1. Over empty background: additive glow must survive instead of vanishing.
    {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let glow_atlas = atlas_from_rgba_with_mode(&mut app, &gpu, &glow_rgba, SpriteAlphaEncoding::Premultiplied);
        spawn_rect_sprite(
            &mut app,
            glow_atlas,
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(4),
            Color::WHITE,
        );
        let light = app.world.spawn();
        app.world.add_component(
            light,
            acacia_light2d::AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(4)]),
        );
        let px = step_and_read(&mut app, &gpu, output);
        assert_eq!(pixel(&px, 16, 32)[0], 0, "empty margin stays black");
        assert!(
            pixel(&px, 48, 32)[0] > 150 && pixel(&px, 48, 32)[1] == 0,
            "additive premultiplied (rgb>0, a=0) sprite texel must not be discarded: got {:?}",
            pixel(&px, 48, 32)
        );
    }

    // 2. Over a layer-1 sprite: empty (0,0,0,0) margin keeps layer 1 intact, while
    //    additive (200,0,0,0) glow adds red and writes layer 4.
    {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let bg_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        let glow_atlas = atlas_from_rgba_with_mode(&mut app, &gpu, &glow_rgba, SpriteAlphaEncoding::Premultiplied);
        spawn_rect_sprite(
            &mut app,
            bg_atlas,
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(1),
            Color::WHITE,
        );
        spawn_rect_sprite(
            &mut app,
            glow_atlas,
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(4),
            Color::WHITE,
        );
        let light = app.world.spawn();
        app.world.add_component(
            light,
            acacia_light2d::AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(4)]),
        );
        let px = step_and_read(&mut app, &gpu, output);
        assert_eq!(
            pixel(&px, 16, 32),
            [0, 0, 0, 255],
            "empty (0,0,0,0) margin must discard and preserve layer 1 beneath"
        );
        let right = pixel(&px, 48, 32);
        assert!(
            right[0] > right[1] + 50,
            "additive glow over opaque sprite must add red and receive layer-4 light: got {right:?}"
        );
    }

    // 3. Straight-alpha transparent white (200, 200, 200, 0) margin must still discard.
    {
        let transparent_white = [200_u8, 200, 200, 0].repeat((SIZE * SIZE) as usize);
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let bg_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        let fg_atlas = atlas_from_rgba_with_mode(&mut app, &gpu, &transparent_white, SpriteAlphaEncoding::Straight);
        spawn_rect_sprite(
            &mut app,
            bg_atlas,
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(1),
            Color::WHITE,
        );
        spawn_rect_sprite(
            &mut app,
            fg_atlas,
            Vec2::splat(SIZE as f32),
            Vec2::ZERO,
            SortLayer::new(4),
            Color::WHITE,
        );
        let light = app.world.spawn();
        app.world.add_component(
            light,
            acacia_light2d::AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(1)]),
        );
        let px = step_and_read(&mut app, &gpu, output);
        assert!(
            pixel(&px, 32, 32)[0] > 80,
            "straight-alpha transparent white margin must discard and preserve layer 1: got {:?}",
            pixel(&px, 32, 32)
        );
    }
}

#[cfg(feature = "acacia-animation2d")]
#[test]
fn additive_premultiplied_zero_alpha_skeleton_slot_is_not_discarded() {
    use acacia_animation2d::skeleton::{
        Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, RegionAttachment2D, ResolvedAttachment2D,
        SKELETON2D_FORMAT_VERSION, SkeletonPose2D, SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D,
        StoredSkinEntry2D,
    };
    use acacia_animation2d::{AnimationPlugin2D, SkeletonRenderPlugin2D, SkeletonRenderer};
    use acacia_shader_groups::CrateRegistry;
    use uuid::Uuid;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let mut glow_rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for _y in 0..SIZE {
        for x in 0..SIZE {
            if x < SIZE / 2 {
                glow_rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                glow_rgba.extend_from_slice(&[200, 0, 0, 0]);
            }
        }
    }

    let extra: &[CrateRegistry] = &[(
        "acacia-animation2d",
        acacia_animation2d::shaders::SKELETON2D_SHADER_VARIANTS,
    )];
    let (mut app, output) = build_lit_app(&gpu, extra, TextureFormat::Rgba8UnormSrgb);
    app.add_plugin(AnimationPlugin2D);
    app.add_plugin(SkeletonRenderPlugin2D);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();

    // Background sprite on layer 1 so we verify empty margin discards and preserves layer 1.
    let bg_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
    spawn_rect_sprite(
        &mut app,
        bg_atlas,
        Vec2::splat(SIZE as f32),
        Vec2::ZERO,
        SortLayer::new(1),
        Color::WHITE,
    );

    let glow_atlas = atlas_from_rgba_with_mode(&mut app, &gpu, &glow_rgba, SpriteAlphaEncoding::Premultiplied);
    let sp = acacia_render2d::engine::sprite_from_atlas(
        glow_atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    );
    let sprite_id = AssetId::from_uuid(Uuid::from_u128(0x9902));
    let stored = StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "additive_glow_skel".into(),
        bones: vec![BoneData2D {
            name: "root".into(),
            parent: None,
            length: 0.0,
            setup: BonePose2D::IDENTITY,
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        }],
        slots: vec![SlotData2D {
            name: "glow".into(),
            bone: 0,
            attachment: Some("quad".into()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Additive,
        }],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".into(),
            skeleton: AssetId::NIL,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries: vec![StoredSkinEntry2D {
                slot: 0,
                name: "quad".into(),
                attachment: Attachment2D::Region(RegionAttachment2D {
                    sprite: sprite_id,
                    offset: Vector2::ZERO,
                    rotation: 0.0,
                    scale: Vector2::ONE,
                    size: Vector2::splat(SIZE as f32),
                    color: Color::WHITE,
                    sequence_frames: Vec::new(),
                }),
            }],
        },
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    };
    let skel = acacia_animation2d::engine::skeleton_from_stored(stored).unwrap();
    for entry in acacia_animation2d::engine::skin_entries(acacia_animation2d::engine::skeleton_default_skin(&skel)) {
        if let ResolvedAttachment2D::Region { sprite, .. } = &entry.attachment {
            let _ = acacia_loader::engine::handle_set_loading(sprite);
            let _ = acacia_loader::engine::handle_set_loaded(sprite, sp.clone());
        }
    }
    let skel_handle = loaded(skel);
    let mut anim = acacia_animation2d::engine::animator_2d_new(skel_handle.clone());
    *acacia_animation2d::engine::animator_2d_pose_mut(&mut anim) = SkeletonPose2D::new(&skel_handle.get().unwrap());

    let skel_entity = app.world.spawn();
    let tf = Transform2D::identity();
    app.world.add_component(skel_entity, anim);
    app.world.add_component(
        skel_entity,
        SkeletonRenderer::default().with_sort_layer(SortLayer::new(4)),
    );
    app.world.add_component(skel_entity, tf);
    app.world.add_component(skel_entity, tf.to_world());

    let light = app.world.spawn();
    app.world.add_component(
        light,
        acacia_light2d::AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(4)]),
    );
    let px = step_and_read(&mut app, &gpu, output);
    assert_eq!(
        pixel(&px, 16, 32),
        [0, 0, 0, 255],
        "empty (0,0,0,0) skeleton margin must discard and preserve layer 1 beneath"
    );
    let right = pixel(&px, 48, 32);
    assert!(
        right[0] > right[1] + 50,
        "additive premultiplied (rgb>0, a=0) skeleton slot must survive and receive layer-4 light: got {right:?}"
    );
}

#[test]
fn polygon_sliced_and_tiled_sprites_respect_target_sort_layers() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let render_with_target = |target_layer: u8| {
        let (mut app, output) = build_lit_app(&gpu, &[], TextureFormat::Rgba8UnormSrgb);
        let grey_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);

        // Left (x = -20, pixel x = 12): polygon SpriteMesh on layer 2.
        let mut poly_inner = acacia_render2d::engine::sprite_from_atlas(
            grey_atlas.clone(),
            Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 48.0)),
            Vec2::splat(0.5),
            1.0,
        );
        acacia_render2d::engine::set_sprite_mesh(
            &mut poly_inner,
            Some(SpriteMesh {
                vertices: vec![
                    Vec2::new(0.0, 0.0),
                    Vec2::new(16.0, 0.0),
                    Vec2::new(16.0, 48.0),
                    Vec2::new(0.0, 48.0),
                ],
                uvs: vec![
                    Vec2::new(0.0, 0.0),
                    Vec2::new(1.0, 0.0),
                    Vec2::new(1.0, 1.0),
                    Vec2::new(0.0, 1.0),
                ],
                indices: vec![0, 1, 2, 0, 2, 3],
            }),
        );
        let poly = app.world.spawn();
        let poly_tf = Transform2D::identity().with_local_position(Vector2::new(-20.0, 0.0));
        app.world.add_component(
            poly,
            acacia_render2d::engine::sprite_renderer_from_handle(loaded(poly_inner)).with_sort_layer(SortLayer::new(2)),
        );
        app.world.add_component(poly, poly_tf);
        app.world.add_component(poly, poly_tf.to_world());

        // Center (x = 0, pixel x = 32): 9-slice sprite on layer 4.
        let bordered = acacia_render2d::engine::sprite_from_data(acacia_render2d::engine::SpriteData {
            atlas: grey_atlas,
            rect: Rect::from_min_max(Vector2::ZERO, Vector2::splat(12.0)),
            trim_rect: None,
            pivot: Vec2::splat(0.5),
            pixels_per_unit: 1.0,
            border: Some(Vec4::splat(3.0)),
            mesh: None,
            physics_shape: None,
            normal_map: None,
            color_space: acacia_core::TextureColorSpace::Srgb,
            premultiplied: true,
            filter: acacia_core::FilterMode::Nearest,
            wrap: acacia_core::TextureWrapMode::Clamp,
        });
        let bordered_handle = loaded(bordered);
        let sliced = app.world.spawn();
        let sliced_tf = Transform2D::identity();
        app.world.add_component(
            sliced,
            acacia_render2d::engine::sprite_renderer_from_handle(bordered_handle.clone())
                .with_draw_mode(SpriteDrawMode::Sliced)
                .with_size(Vector2::new(16.0, 48.0))
                .unwrap()
                .with_sort_layer(SortLayer::new(4)),
        );
        app.world.add_component(sliced, sliced_tf);
        app.world.add_component(sliced, sliced_tf.to_world());

        // Right (x = +20, pixel x = 52): tiled sprite on layer 6.
        let tiled = app.world.spawn();
        let tiled_tf = Transform2D::identity().with_local_position(Vector2::new(20.0, 0.0));
        app.world.add_component(
            tiled,
            acacia_render2d::engine::sprite_renderer_from_handle(bordered_handle)
                .with_draw_mode(SpriteDrawMode::Tiled)
                .with_size(Vector2::new(16.0, 48.0))
                .unwrap()
                .with_sort_layer(SortLayer::new(6)),
        );
        app.world.add_component(tiled, tiled_tf);
        app.world.add_component(tiled, tiled_tf.to_world());

        let light = app.world.spawn();
        app.world.add_component(
            light,
            acacia_light2d::AmbientLight::default().with_target_sort_layers(vec![SortLayer::new(target_layer)]),
        );
        step_and_read(&mut app, &gpu, output)
    };

    for (target, lit_x, dark_xs, label) in [
        (2_u8, 12_u32, [32_u32, 52], "polygon"),
        (4, 32, [12, 52], "sliced"),
        (6, 52, [12, 32], "tiled"),
    ] {
        let px = render_with_target(target);
        assert!(
            pixel(&px, lit_x, 32)[0] > 80,
            "{label} sprite on layer {target} must be lit: got {:?}",
            pixel(&px, lit_x, 32)
        );
        for dark_x in dark_xs {
            assert_eq!(
                pixel(&px, dark_x, 32),
                [0, 0, 0, 255],
                "non-matching sprite at x={dark_x} must stay dark under layer-{target} light"
            );
        }
    }
}
