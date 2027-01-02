use super::sprite_mask::{mask_world, pixel_at, solid_sprite};
use super::*;
use crate::sorting_group::SortingGroup;
use crate::sprite_mask::SpriteMaskInteraction;
use acacia_app::SortOrder;
use acacia_core::{AssetRef, Vector2, Vector4};
use acacia_ecs::Parent;

#[test]
fn sorting_group_atomic_multi_atlas_nested_tie_break_and_scoped_mask() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    for allow_bindless in [true, false] {
        // 1. Atomic multi-atlas SortingGroup between bg (order 4) and fg (order 6),
        // plus disablement invalidation on a second frame.
        {
            let mut textures = TextureStore::new();
            let mut world = mask_world();
            let red = solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 16);
            let green = solid_sprite(&gpu, &mut textures, [0, 255, 0, 255], 16);
            let blue = solid_sprite(&gpu, &mut textures, [0, 0, 255, 255], 16);
            let yellow = solid_sprite(&gpu, &mut textures, [255, 255, 0, 255], 16);

            // Background (order 4, red) covers full 16x16.
            let bg = world.spawn();
            world.add_component(
                bg,
                crate::engine::sprite_renderer_from_handle(red).with_sort_order(SortOrder::new(4)),
            );
            world.add_component(bg, acacia_ecs::Transform2D::identity().to_world());

            // Foreground (order 6, yellow) covers right half x in [8..16).
            let fg = world.spawn();
            world.add_component(
                fg,
                crate::engine::sprite_renderer_from_handle(yellow).with_sort_order(SortOrder::new(6)),
            );
            world.add_component(
                fg,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(4.0, 0.0))
                    .with_local_scale(Vector2::new(0.5, 1.0))
                    .to_world(),
            );

            // SortingGroup at order 5 with multi-atlas children:
            // child_low (order -50, blue) covers full 16x16;
            // child_high (order 100, green) covers bottom half (screen y in [8..16)).
            let group = world.spawn();
            world.add_component(group, SortingGroup::new().with_sort_order(SortOrder::new(5)));
            world.add_component(group, acacia_ecs::Transform2D::identity().to_world());

            let child_low = world.spawn();
            world.add_component(child_low, Parent(group));
            world.add_component(
                child_low,
                crate::engine::sprite_renderer_from_handle(blue).with_sort_order(SortOrder::new(-50)),
            );
            world.add_component(child_low, acacia_ecs::Transform2D::identity().to_world());

            let child_high = world.spawn();
            world.add_component(child_high, Parent(group));
            world.add_component(
                child_high,
                crate::engine::sprite_renderer_from_handle(green).with_sort_order(SortOrder::new(100)),
            );
            world.add_component(
                child_high,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(0.0, -4.0))
                    .with_local_scale(Vector2::new(1.0, 0.5))
                    .to_world(),
            );

            let pixels =
                filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
            // Top-left (4, 4): child_low (-50) inside group (5) draws ON TOP of bg (4) -> blue.
            assert_eq!(
                pixel_at(&pixels, 16, 4, 4),
                [0, 0, 255, 255],
                "bindless={allow_bindless}: group above bg"
            );
            // Bottom-left (4, 12): child_high (100) draws ON TOP of child_low (-50) across atlases.
            assert_eq!(
                pixel_at(&pixels, 16, 4, 12),
                [0, 255, 0, 255],
                "bindless={allow_bindless}: intra-group painter order across atlases"
            );
            // Bottom-right (12, 12): fg (6) draws ON TOP of group (5) despite child_high order 100.
            assert_eq!(
                pixel_at(&pixels, 16, 12, 12),
                [255, 255, 0, 255],
                "bindless={allow_bindless}: group stays below fg"
            );

            // Disable SortingGroup on frame 2: child_high (100) now draws ON TOP of fg (6) -> green.
            world.set_component_enabled::<SortingGroup>(group, false);
            let pixels2 =
                filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
            assert_eq!(
                pixel_at(&pixels2, 16, 12, 12),
                [0, 255, 0, 255],
                "bindless={allow_bindless}: disabled SortingGroup releases child_high above fg"
            );
            // Top-left (4, 4): child_low (-50) now falls behind bg (4) -> red.
            assert_eq!(
                pixel_at(&pixels2, 16, 4, 4),
                [255, 0, 0, 255],
                "bindless={allow_bindless}: disabled SortingGroup releases child_low behind bg"
            );
        }

        // 2. Tied SortingGroups never interleave, nested SortingGroups preserve hierarchy,
        // and SpriteMask inside G_0 scopes strictly to G_0 without leaking to G_1.
        {
            let mut textures = TextureStore::new();
            let mut world = mask_world();
            let white = solid_sprite(&gpu, &mut textures, [255, 255, 255, 255], 16);
            let red = solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 16);
            let green = solid_sprite(&gpu, &mut textures, [0, 255, 0, 255], 16);
            let blue = solid_sprite(&gpu, &mut textures, [0, 0, 255, 255], 16);
            let cyan = solid_sprite(&gpu, &mut textures, [0, 255, 255, 255], 16);

            let g0 = world.spawn();
            world.add_component(g0, SortingGroup::new().with_sort_order(SortOrder::new(5)));
            world.add_component(g0, acacia_ecs::Transform2D::identity().to_world());

            let g1 = world.spawn();
            world.add_component(g1, SortingGroup::new().with_sort_order(SortOrder::new(5)));
            world.add_component(g1, acacia_ecs::Transform2D::identity().to_world());

            // Nested sub-group inside g0 at order 2, with a child at order 50 (red) on left half.
            let sub = world.spawn();
            world.add_component(sub, Parent(g0));
            world.add_component(sub, SortingGroup::new().with_sort_order(SortOrder::new(2)));
            world.add_component(sub, acacia_ecs::Transform2D::identity().to_world());

            let sub_child = world.spawn();
            world.add_component(sub_child, Parent(sub));
            world.add_component(
                sub_child,
                crate::engine::sprite_renderer_from_handle(red).with_sort_order(SortOrder::new(50)),
            );
            world.add_component(
                sub_child,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(-4.0, 0.0))
                    .with_local_scale(Vector2::new(0.5, 1.0))
                    .to_world(),
            );

            // Direct child of g0 at order 10 (green, VisibleInsideMask) + SpriteMask inside g0.
            let g0_mask = world.spawn();
            world.add_component(g0_mask, Parent(g0));
            world.add_component(g0_mask, crate::engine::sprite_mask_from_handle(white));
            world.add_component(g0_mask, acacia_ecs::Transform2D::identity().to_world());

            let g0_direct = world.spawn();
            world.add_component(g0_direct, Parent(g0));
            world.add_component(
                g0_direct,
                crate::engine::sprite_renderer_from_handle(green)
                    .with_sort_order(SortOrder::new(10))
                    .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
            );
            world.add_component(
                g0_direct,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(-4.0, 0.0))
                    .with_local_scale(Vector2::new(0.5, 1.0))
                    .to_world(),
            );

            // High-order child in g0 (500, cyan) and low-order child in g1 (-500, blue) on top-right.
            let g0_high = world.spawn();
            world.add_component(g0_high, Parent(g0));
            world.add_component(
                g0_high,
                crate::engine::sprite_renderer_from_handle(cyan.clone()).with_sort_order(SortOrder::new(500)),
            );
            world.add_component(
                g0_high,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(4.0, 4.0))
                    .with_local_scale(Vector2::splat(0.5))
                    .to_world(),
            );

            let g1_low = world.spawn();
            world.add_component(g1_low, Parent(g1));
            world.add_component(
                g1_low,
                crate::engine::sprite_renderer_from_handle(blue).with_sort_order(SortOrder::new(-500)),
            );
            world.add_component(
                g1_low,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(4.0, 4.0))
                    .with_local_scale(Vector2::splat(0.5))
                    .to_world(),
            );

            // VisibleInsideMask child in g1 on bottom-right: g0's scoped mask must NOT reveal it.
            let g1_masked = world.spawn();
            world.add_component(g1_masked, Parent(g1));
            world.add_component(
                g1_masked,
                crate::engine::sprite_renderer_from_handle(cyan)
                    .with_sort_order(SortOrder::new(0))
                    .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask),
            );
            world.add_component(
                g1_masked,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(4.0, -4.0))
                    .with_local_scale(Vector2::splat(0.5))
                    .to_world(),
            );

            let pixels =
                filter_mode::render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
            // Left (4, 8): g0_direct (order 10, masked inside g0) beats sub_child (sub 2, child 50).
            assert_eq!(
                pixel_at(&pixels, 16, 4, 8),
                [0, 255, 0, 255],
                "bindless={allow_bindless}: nested group order + g0 scoped mask"
            );
            // Top-right (12, 4): g1_low (-500) draws ON TOP of g0_high (500) with no interleaving.
            assert_eq!(
                pixel_at(&pixels, 16, 12, 4),
                [0, 0, 255, 255],
                "bindless={allow_bindless}: tied SortingGroups must not interleave"
            );
            // Bottom-right (12, 12): g1_masked stays hidden after g0's scoped mask decrements.
            assert_eq!(
                pixel_at(&pixels, 16, 12, 12),
                [0, 0, 0, 255],
                "bindless={allow_bindless}: g0 scoped SpriteMask must not leak into g1"
            );
        }
    }
}

const PALETTE_OUTLINE_WGSL: &str = r#"
#import "@acacia/render2d/sprite_material.wgsl"

@vertex
fn vs_sprite(input: AcaciaSpriteVertexInput) -> AcaciaSpriteVertexOutput {
    return acacia_sprite_vertex(input);
}

@fragment
fn fs_sprite(input: AcaciaSpriteVertexOutput) -> @location(0) vec4<f32> {
    let texel = acacia_sprite_sample_straight(input, input.uv);
    if (texel.a > 0.5) {
        let swapped = textureSampleLevel(
            palette_lut,
            palette_sampler,
            vec2<f32>(texel.r, material.palette_row),
            0.0,
        );
        return acacia_sprite_output(input, vec4<f32>(swapped.rgb, texel.a));
    }
    if (material.use_outline > 0.5) {
        let step = acacia_sprite_texel_size();
        let a_l = acacia_sprite_sample_in_bounds(input, input.uv + vec2<f32>(-step.x, 0.0)).a;
        let a_r = acacia_sprite_sample_in_bounds(input, input.uv + vec2<f32>(step.x, 0.0)).a;
        let a_u = acacia_sprite_sample_in_bounds(input, input.uv + vec2<f32>(0.0, -step.y)).a;
        let a_d = acacia_sprite_sample_in_bounds(input, input.uv + vec2<f32>(0.0, step.y)).a;
        let neighbor = max(max(a_l, a_r), max(a_u, a_d));
        if (neighbor > 0.5) {
            return acacia_sprite_output(input, material.outline_color);
        }
    }
    return acacia_sprite_output(input, vec4<f32>(0.0));
}
"#;

fn encode_rgba8_atex(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = b"ATEX".to_vec();
    for val in [
        acacia_image::ATEX_VERSION,
        width,
        height,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        pixels.len() as u32,
    ] {
        bytes.extend_from_slice(&val.to_le_bytes());
    }
    bytes.extend_from_slice(pixels);
    bytes
}

struct SpriteMaterialFixture {
    library: Arc<ShaderLibrary>,
    wgsl_id: AssetId,
    wgsl_asset: acacia_shader::Shader,
    shader_id: AssetId,
    shader_asset: acacia_render::material::MaterialShader,
    lut_id: AssetId,
    lut_bytes: Vec<u8>,
}

fn compile_sprite_material_fixture(gpu: &GpuDevice) -> SpriteMaterialFixture {
    use acacia_core::{AssetRef, CompareFunction, FilterMode, TextureColorSpace};
    use acacia_render::material::{
        MaterialBlendMode, MaterialCullMode, MaterialPass, MaterialPassTag, MaterialProperty, MaterialPropertyKind,
        MaterialSampler, MaterialShader, MaterialTextureBinding, TextureSampler,
    };
    use acacia_rhi::ShaderStages;
    use acacia_shader::{MaterialInputType, MaterialInputs};
    use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};

    let backend = match gpu.backend().id {
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        other => panic!("unsupported backend {other:?}"),
    };
    let project = [ProjectShaderSource {
        surface: None,
        library_key: "project://palette_outline_sprite".to_string(),
        virtual_path: "assets/shaders/palette_outline_sprite.wgsl".to_string(),
        source: MaterialInputs::new(
            2,
            false,
            [
                ("outline_color", MaterialInputType::Vec4),
                ("palette_row", MaterialInputType::Float),
                ("use_outline", MaterialInputType::Float),
                ("palette_lut", MaterialInputType::Texture2D),
            ],
            ["palette_sampler"],
        )
        .unwrap()
        .declare_after(PALETTE_OUTLINE_WGSL),
    }];
    let (library, built) = build_player_shader_library(
        &[
            ("acacia-render2d", crate::RENDER2D_SHADER_VARIANTS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ],
        &project,
        &[],
        &[backend],
        None,
        &|| false,
    )
    .expect("compile player shader library with custom sprite material");
    let wgsl_asset = built[0].asset.clone().expect("custom sprite shader asset");
    let wgsl_id = AssetId::new();
    let shader_id = AssetId::new();
    let lut_id = AssetId::new();
    let nearest_sampler = TextureSampler {
        wrap_u: acacia_core::TextureWrapMode::Clamp,
        wrap_v: acacia_core::TextureWrapMode::Clamp,
        mag: FilterMode::Nearest,
        min: FilterMode::Nearest,
        mip: FilterMode::Nearest,
    };
    let shader_asset = MaterialShader {
        schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
        shader: AssetRef::new(wgsl_id),
        abi_digest: [1; 32],
        interface_digest: [2; 32],
        descriptor_digest: [3; 32],
        uniform_size: 32,
        uniform_visibility: ShaderStages::FRAGMENT,
        properties: vec![
            MaterialProperty::uniform(
                "outline_color",
                MaterialPropertyKind::Color,
                0,
                MaterialPropertyKind::Color.default_value(),
            ),
            MaterialProperty::uniform(
                "palette_row",
                MaterialPropertyKind::Float,
                16,
                MaterialPropertyKind::Float.default_value(),
            ),
            MaterialProperty::uniform(
                "use_outline",
                MaterialPropertyKind::Float,
                20,
                MaterialPropertyKind::Float.default_value(),
            ),
            MaterialProperty::texture_binding(
                "palette_lut",
                lut_id,
                MaterialTextureBinding {
                    binding: 1,
                    sampler_binding: 2,
                    visibility: ShaderStages::FRAGMENT,
                    color_space: TextureColorSpace::Srgb,
                },
            ),
        ],
        samplers: vec![MaterialSampler {
            name: "palette_sampler".to_string(),
            binding: 2,
            visibility: ShaderStages::FRAGMENT,
            state: nearest_sampler,
        }],
        render: acacia_render::material::MaterialShaderRender::Passes {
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
    // 2x2 palette LUT:
    // row 0 (v=0.25): [blue, green]
    // row 1 (v=0.75): [yellow, cyan]
    let lut_pixels: [u8; 16] = [
        0, 0, 255, 255, 0, 255, 0, 255, // row 0
        255, 255, 0, 255, 0, 255, 255, 255, // row 1
    ];
    SpriteMaterialFixture {
        library: Arc::new(library),
        wgsl_id,
        wgsl_asset,
        shader_id,
        shader_asset,
        lut_id,
        lut_bytes: encode_rgba8_atex(2, 2, &lut_pixels),
    }
}

fn populate_sprite_material_server(
    fixture: &SpriteMaterialFixture,
    instances: &[(AssetId, [f32; 4], f32, f32)],
) -> (
    acacia_loader::AssetServer,
    Vec<Handle<acacia_render::material::MaterialInstance>>,
) {
    use acacia_binary::{binary_value, to_value};
    use acacia_core::{AssetRef, TextureColorSpace};
    use acacia_loader::{AssetServer, DevelopmentCatalog, MemoryProvider};
    use acacia_render::engine::{MaterialInstanceData, material_instance_from_data};
    use acacia_render::material::{
        MaterialInstance, MaterialInstanceLoader, MaterialInstanceTexture, MaterialShader, MaterialShaderLoader,
    };
    use acacia_shader::{Shader, ShaderLoader};

    let mut server = AssetServer::new();
    server.register_loader(ShaderLoader);
    server.register_loader(MaterialShaderLoader);
    server.register_loader(MaterialInstanceLoader);
    server.register_loader(acacia_image::ImageLoader);

    let mut catalog = DevelopmentCatalog::new();
    let mut provider = MemoryProvider::new();
    catalog.register(fixture.wgsl_id, Shader::TYPE_NAME, "sprite_fx.wgsl", None);
    catalog.register(
        fixture.shader_id,
        MaterialShader::TYPE_NAME,
        "sprite_fx.shader.acaciadata",
        None,
    );
    catalog.register(fixture.lut_id, acacia_image::Texture::TYPE_NAME, "lut.atex", None);

    provider.insert(
        fixture.wgsl_id,
        acacia_shader::engine::encode_shader(&fixture.wgsl_asset).unwrap(),
    );
    provider.insert(
        fixture.shader_id,
        binary_value::encode(&to_value(&fixture.shader_asset).unwrap()).unwrap(),
    );
    provider.insert(fixture.lut_id, fixture.lut_bytes.clone());

    for &(id, outline, palette_row, use_outline) in instances {
        let inst = material_instance_from_data(MaterialInstanceData {
            surface: None,
            shader: AssetRef::new(fixture.shader_id),
            shader_descriptor_digest: fixture.shader_asset.descriptor_digest,
            value_digest: [7; 32],
            uniform_words: vec![
                outline[0].to_bits(),
                outline[1].to_bits(),
                outline[2].to_bits(),
                outline[3].to_bits(),
                palette_row.to_bits(),
                use_outline.to_bits(),
                0,
                0,
            ],
            textures: vec![MaterialInstanceTexture {
                name: "palette_lut".to_string(),
                binding: 1,
                sampler_binding: 2,
                color_space: TextureColorSpace::Srgb,
                texture: AssetRef::new(fixture.lut_id),
            }],
        });
        catalog.register(id, MaterialInstance::TYPE_NAME, &format!("inst_{id}.acaciadata"), None);
        provider.insert(id, binary_value::encode(&to_value(&inst).unwrap()).unwrap());
    }

    server.add_catalog(catalog);
    server.add_provider(provider);

    let h_wgsl = server.load::<Shader>(fixture.wgsl_id);
    let h_shader = server.load::<MaterialShader>(fixture.shader_id);
    let h_lut = server.load::<acacia_image::Texture>(fixture.lut_id);
    let handles: Vec<_> = instances
        .iter()
        .map(|&(id, _, _, _)| server.load::<MaterialInstance>(id))
        .collect();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        server.process_dependencies();
        if !server.has_loads_in_flight()
            && h_wgsl.get().is_some()
            && h_shader.get().is_some()
            && h_lut.get().is_some()
            && handles.iter().all(|h| h.get().is_some())
        {
            break;
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::yield_now();
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    assert!(h_wgsl.get().is_some() && h_shader.get().is_some() && h_lut.get().is_some());
    assert!(handles.iter().all(|h| h.get().is_some()));
    (server, handles)
}

#[test]
fn custom_sprite_material_palette_swap_outline_draw_modes_sorting_group_and_mask() {
    use crate::renderer::SpriteDrawMode;
    use crate::sprite_asset::SpriteMesh;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let adapter = gpu.adapter_info().name.clone();
    let fixture = compile_sprite_material_fixture(&gpu);
    let mat_green_outline_id = AssetId::new();
    let mat_cyan_id = AssetId::new();

    for allow_bindless in [true, false] {
        // 1. Simple sprite with palette swap + atlas-safe pixel outline.
        {
            let mut textures = TextureStore::new();
            let mut world = mask_world();
            let (server, handles) = populate_sprite_material_server(
                &fixture,
                &[
                    (mat_green_outline_id, [1.0, 0.0, 1.0, 1.0], 0.25, 1.0),
                    (mat_cyan_id, [0.0, 0.0, 0.0, 0.0], 0.75, 0.0),
                ],
            );
            world.insert_resource(server);

            // 8x8 atlas: sprite occupies [0..4, 0..4), with a bright neighbor pixel at (4, 0) outside the rect.
            let mut atlas_pixels = vec![0u8; 8 * 8 * 4];
            for y in 1..3 {
                for x in 1..3 {
                    let i = (y * 8 + x) * 4;
                    atlas_pixels[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
                }
            }
            // Bright opaque neighbor just outside the sprite's 4x4 rect at x=4, y=0.
            let outside_i = 4 * 4;
            atlas_pixels[outside_i..outside_i + 4].copy_from_slice(&[255, 255, 255, 255]);

            let atlas = filter_mode::upload_rgba8_atlas(
                &gpu,
                &mut textures,
                8,
                8,
                &atlas_pixels,
                acacia_core::FilterMode::Nearest,
            );
            let outlined_sprite = loaded(
                AssetId::new(),
                crate::engine::sprite_from_atlas(
                    atlas,
                    Rect::from_min_max(Vector2::ZERO, Vector2::splat(4.0)),
                    Vec2::splat(0.5),
                    1.0,
                ),
            );

            let e = world.spawn();
            world.add_component(
                e,
                crate::engine::sprite_renderer_from_handle(outlined_sprite)
                    .with_material(Some(AssetRef::new(handles[0].id()))),
            );
            world.add_component(
                e,
                acacia_ecs::Transform2D::identity()
                    .with_local_scale(Vector2::splat(2.0))
                    .to_world(),
            );

            let pixels = filter_mode::render_sprites_rgba8(
                &mut world,
                &gpu,
                &fixture.library,
                &mut textures,
                16,
                16,
                allow_bindless,
            );
            // Center (8, 8): red texel swapped through LUT row 0 col 1 -> green [0, 255, 0, 255].
            assert_eq!(
                pixel_at(&pixels, 16, 8, 8),
                [0, 255, 0, 255],
                "adapter={adapter} bindless={allow_bindless}: custom palette swap must turn red center green"
            );
            // 4-neighbor border (8, 5): transparent inside sprite, adjacent to center -> magenta outline.
            assert_eq!(
                pixel_at(&pixels, 16, 8, 5),
                [255, 0, 255, 255],
                "adapter={adapter} bindless={allow_bindless}: 4-neighbor pixel must draw magenta outline"
            );
            // Top-right corner of sprite (11, 5): adjacent to bright neighbor OUTSIDE sprite rect at x=4,
            // must NOT bleed into outline thanks to acacia_sprite_sample_in_bounds.
            assert_eq!(
                pixel_at(&pixels, 16, 11, 5),
                [0, 0, 0, 255],
                "adapter={adapter} bindless={allow_bindless}: outline must not bleed across atlas rect border"
            );
        }

        // 2. Sliced, Tiled, flipped polygon SpriteMesh, SortingGroup interleaving, and SpriteMask stencil.
        {
            let mut textures = TextureStore::new();
            let mut world = mask_world();
            let (server, handles) = populate_sprite_material_server(
                &fixture,
                &[
                    (mat_green_outline_id, [1.0, 0.0, 1.0, 1.0], 0.25, 0.0),
                    (mat_cyan_id, [0.0, 0.0, 0.0, 0.0], 0.75, 0.0),
                ],
            );
            world.insert_resource(server);

            let red_4 = solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 4);
            let mut bordered = (*red_4.get().unwrap()).clone();
            bordered.border = Some(Vector4::splat(1.0));
            let bordered_sprite = loaded(AssetId::new(), bordered);

            let mut poly = (*solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 8).get().unwrap()).clone();
            poly.mesh = Some(SpriteMesh {
                vertices: vec![Vec2::new(0.0, 0.0), Vec2::new(8.0, 0.0), Vec2::new(0.0, 8.0)],
                uvs: vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)],
                indices: vec![0, 1, 2],
            });
            let poly_sprite = loaded(AssetId::new(), poly);

            let mask_sprite = solid_sprite(&gpu, &mut textures, [255, 255, 255, 255], 8);
            let mask = world.spawn();
            world.add_component(mask, crate::engine::sprite_mask_from_handle(mask_sprite));
            world.add_component(
                mask,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(-4.0, -4.0))
                    .to_world(),
            );

            // Background built-in red (order 4) covers entire 16x16.
            let bg_red = solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 16);
            let bg = world.spawn();
            world.add_component(
                bg,
                crate::engine::sprite_renderer_from_handle(bg_red).with_sort_order(SortOrder::new(4)),
            );
            world.add_component(bg, acacia_ecs::Transform2D::identity().to_world());

            // Foreground built-in blue (order 6) covers bottom-right [8..16, 8..16).
            let fg_blue = solid_sprite(&gpu, &mut textures, [0, 0, 255, 255], 8);
            let fg = world.spawn();
            world.add_component(
                fg,
                crate::engine::sprite_renderer_from_handle(fg_blue).with_sort_order(SortOrder::new(6)),
            );
            world.add_component(
                fg,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(4.0, -4.0))
                    .to_world(),
            );

            // SortingGroup at order 5 holds custom-material Sliced, Tiled, and flipped polygon sprites.
            let group = world.spawn();
            world.add_component(group, SortingGroup::new().with_sort_order(SortOrder::new(5)));
            world.add_component(group, acacia_ecs::Transform2D::identity().to_world());

            // Sliced custom-material cyan (order 0) covers full 16x16 inside group (5): beats bg (4), below fg (6).
            let sliced = world.spawn();
            world.add_component(sliced, Parent(group));
            world.add_component(
                sliced,
                crate::engine::sprite_renderer_from_handle(bordered_sprite.clone())
                    .with_draw_mode(SpriteDrawMode::Sliced)
                    .with_size(Vector2::splat(16.0))
                    .expect("size")
                    .with_sort_order(SortOrder::new(0))
                    .with_material(Some(AssetRef::new(handles[1].id()))),
            );
            world.add_component(sliced, acacia_ecs::Transform2D::identity().to_world());

            // Tiled custom-material green (order 100 inside group 5) covers upper-right [8..16, 0..8).
            let tiled = world.spawn();
            world.add_component(tiled, Parent(group));
            world.add_component(
                tiled,
                crate::engine::sprite_renderer_from_handle(bordered_sprite)
                    .with_draw_mode(SpriteDrawMode::Tiled)
                    .with_size(Vector2::splat(8.0))
                    .expect("size")
                    .with_sort_order(SortOrder::new(100))
                    .with_material(Some(AssetRef::new(handles[0].id()))),
            );
            world.add_component(
                tiled,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(4.0, 4.0))
                    .to_world(),
            );

            // Flipped polygon SpriteMesh (order 200 inside group 5) with VisibleInsideMask in lower-left [0..8, 8..16).
            // Flipping X mirrors the triangle from lower-left corner to lower-right corner of the 8x8 quad,
            // testing cull_mode = None so negative-scale winding is never backface-culled.
            let poly_entity = world.spawn();
            world.add_component(poly_entity, Parent(group));
            world.add_component(
                poly_entity,
                crate::engine::sprite_renderer_from_handle(poly_sprite)
                    .with_flip(true, false)
                    .with_sort_order(SortOrder::new(200))
                    .with_mask_interaction(SpriteMaskInteraction::VisibleInsideMask)
                    .with_material(Some(AssetRef::new(handles[0].id()))),
            );
            world.add_component(
                poly_entity,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(-4.0, -4.0))
                    .to_world(),
            );

            let pixels = filter_mode::render_sprites_rgba8(
                &mut world,
                &gpu,
                &fixture.library,
                &mut textures,
                16,
                16,
                allow_bindless,
            );
            // Upper-left (4, 4): Sliced custom cyan inside group (5) draws over bg (4).
            assert_eq!(
                pixel_at(&pixels, 16, 4, 4),
                [0, 255, 255, 255],
                "adapter={adapter} bindless={allow_bindless}: Sliced custom material inside group"
            );
            // Upper-right (12, 4): Tiled custom green (order 100) draws over Sliced (order 0) inside group.
            assert_eq!(
                pixel_at(&pixels, 16, 12, 4),
                [0, 255, 0, 255],
                "adapter={adapter} bindless={allow_bindless}: Tiled custom material inside group"
            );
            // Lower-right (12, 12): built-in fg blue (order 6) stays on top of group (5).
            assert_eq!(
                pixel_at(&pixels, 16, 12, 12),
                [0, 0, 255, 255],
                "adapter={adapter} bindless={allow_bindless}: fg (order 6) beats SortingGroup (order 5)"
            );
            // Lower-left inside mask, inside flipped triangle (6, 10): green polygon draws on top of cyan sliced.
            assert_eq!(
                pixel_at(&pixels, 16, 6, 10),
                [0, 255, 0, 255],
                "adapter={adapter} bindless={allow_bindless}: flipped polygon custom material visible inside mask"
            );
            // Lower-left inside mask, outside flipped triangle (2, 14): cyan sliced shows through.
            assert_eq!(
                pixel_at(&pixels, 16, 2, 14),
                [0, 255, 255, 255],
                "adapter={adapter} bindless={allow_bindless}: non-triangle pixel shows cyan sliced"
            );
        }
    }
}

#[cfg(feature = "lighting-2d")]
#[test]
fn custom_sprite_material_writes_a_flat_normal_and_its_sort_layer_in_the_lit_pass() {
    use crate::camera2d::{Camera2D, ScreenSize};
    use crate::render_feature::SPRITE_NORMAL_TARGET;
    use crate::units::PixelsPerUnit;
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, FrameTarget};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let fixture = compile_sprite_material_fixture(&gpu);
    let mat_id = AssetId::new();
    let (server, handles) = populate_sprite_material_server(&fixture, &[(mat_id, [0.0; 4], 0.25, 0.0)]);

    let mut textures = TextureStore::new();
    let mut world = mask_world();
    world.insert_resource(server);
    world.insert_resource(acacia_light2d::LightActive2D);
    world.insert_resource(gpu.clone());
    world.insert_resource(ScreenSize::new(16, 16));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(ShaderVariantCache::new(Arc::clone(&fixture.library)));
    world.insert_resource(RenderTargetSettings::default());

    let resources = SpriteRenderResources::new(&gpu, &fixture.library, TextureFormat::Rgba8Unorm, &mut textures)
        .expect("build sprite render resources");
    world.insert_resource(resources);

    let color_handle = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        )
        .with_label("render2d.gpu_test.custom_material_lit_color"),
    );
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        color_handle,
        16,
        16,
        TextureFormat::Rgba8Unorm,
    ));

    let normal_handle = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            crate::pipeline::SPRITE_NORMAL_FORMAT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        )
        .with_label("render2d.gpu_test.custom_material_lit_normal"),
    );

    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(cam, WorldTransform2D::default());

    let red = solid_sprite(&gpu, &mut textures, [255, 0, 0, 255], 16);
    let e = world.spawn();
    world.add_component(
        e,
        crate::engine::sprite_renderer_from_handle(red)
            .with_sort_layer(acacia_app::SortLayer::new(5))
            .with_material(Some(AssetRef::new(handles[0].id()))),
    );
    world.add_component(e, acacia_ecs::Transform2D::identity().to_world());

    crate::view_uniform::prepare_sprite_view_uniform_system(&mut world);
    crate::frame_prep::prepare_sprite_frame_system(&mut world);

    let mut graph = RhiRenderGraph::new(16, 16);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, color_handle);
    graph.import_texture(SPRITE_NORMAL_TARGET, normal_handle);
    acacia_render::engine::run_feature_passes(&crate::AcaciaSpritesFeature::default(), &mut graph, &world);
    assert!(graph.has_resource(SPRITE_NORMAL_TARGET));
    graph.add_compute_pass("consume_lit_mrt", |builder| {
        builder.read(FRAME_TARGET_GRAPH_OUTPUT);
        builder.read(SPRITE_NORMAL_TARGET);
        builder.read(acacia_light2d::SHADOW_MAP_2D_NAME);
        builder.set_side_effect();
        builder.set_compute_execute(|_, _| {});
    });
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let mut buffers = BufferStore::new();
    let pipeline_cache = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    graph
        .execute_with_world(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipeline_cache,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("execute lit MRT custom sprite material render pass");

    let pixels = filter_mode::block_on_gpu(
        &gpu,
        acacia_gpu::read_texture_rgba8(&gpu, textures.texture(color_handle).expect("color target"), 16, 16),
    );
    assert_eq!(
        pixel_at(&pixels, 16, 8, 8),
        [0, 255, 0, 255],
        "custom material must render swapped green into lit MRT color target"
    );

    let staging = gpu
        .create_buffer(&acacia_rhi::BufferDescriptor::labeled(
            "render2d.gpu_test.custom_material_lit_normal_readback",
            256 * 16,
            acacia_rhi::BufferUsages::MAP_READ | acacia_rhi::BufferUsages::COPY_DST,
        ))
        .expect("create normal readback buffer");
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("render2d.gpu_test.custom_material_lit_normal_copy"),
    });
    encoder.copy_texture_to_buffer(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(normal_handle).expect("normal target"),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        acacia_gpu::api::TexelCopyBufferInfo {
            buffer: &staging,
            layout: acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(16),
            },
        },
        Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish()).expect("submit normal readback");
    let normal_raw =
        filter_mode::block_on_gpu(&gpu, gpu.read_buffer(&staging, 0..(256 * 16), None)).expect("read normal");
    let center = ((8 * 256) + (8 * 8)) as usize;
    let normal_rgba = [
        half::f16::from_le_bytes([normal_raw[center], normal_raw[center + 1]]).to_f32(),
        half::f16::from_le_bytes([normal_raw[center + 2], normal_raw[center + 3]]).to_f32(),
        half::f16::from_le_bytes([normal_raw[center + 4], normal_raw[center + 5]]).to_f32(),
        half::f16::from_le_bytes([normal_raw[center + 6], normal_raw[center + 7]]).to_f32(),
    ];
    assert_eq!(
        normal_rgba,
        [0.0, 0.0, 1.0, 5.0],
        "a custom sprite shader that returns only a color is lit as a flat sprite on its layer"
    );
}
