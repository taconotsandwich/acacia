use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::sync::Arc;

use acacia_app::{App, SortLayer, SortOrder};
use acacia_binary::{binary_value, to_value};
use acacia_core::{Asset, AssetId, Color, CompareFunction, Entity, ShaderBackend, TextureColorSpace, Vector2};
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_image::{ImageFormat, Texture};
use acacia_loader::{AssetServer, DevelopmentCatalog, MemoryProvider};
use acacia_render::RenderTargetSettings;
use acacia_render::material::{
    MaterialBlendMode, MaterialCullMode, MaterialInstance, MaterialInstanceLoader, MaterialInstanceTexture,
    MaterialPass, MaterialPassTag, MaterialProperty, MaterialPropertyKind, MaterialSampler, MaterialShader,
    MaterialShaderLoader, MaterialTextureBinding, TextureSampler,
};
use acacia_rhi::{ShaderStages, TextureFormat};
use acacia_shader::{MaterialInputType, MaterialInputs, Shader, ShaderLibrary, ShaderLoader, ShaderVariantCache};
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};
use acacia_ui::UIPlugin;
use acacia_ui_mount::UIDocumentStore;
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use acacia_ui_mount::engine::document_from_world;
use acacia_ui_paint::UIGpuBuffers;
use acacia_ui_paint::feature::AcaciaUIOverlayFeature;
use acacia_value::Value;
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use super::{CanvasMode, SIZE, assert_pixel, render_prepared};

/// A color whose channels all differ, in sRGB bytes.
const TINT: [u8; 4] = [230, 120, 60, 255];

const CUSTOM_SHADER_WGSL: &str = r#"
#import "@acacia/ui/material.wgsl"

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> AcaciaUIVertexOutput {
    return acacia_ui_vertex(vertex_index);
}

@fragment
fn fs_main(input: AcaciaUIVertexOutput) -> @location(0) vec4<f32> {
    var base = mix(material.tint, vec4<f32>(0.0, 1.0, 0.0, 1.0), clamp(material.mix_amount, 0.0, 1.0));
    if (material.use_tex > 0.5) {
        base = textureSampleLevel(tex, tex_sampler, input.uv, 0.0);
    }
    if (material.use_coverage > 0.5) {
        return acacia_ui_masked_output(input, base);
    }
    return acacia_ui_output(input, base);
}
"#;

struct MaterialFixture {
    library: Arc<ShaderLibrary>,
    wgsl_id: AssetId,
    wgsl_asset: Shader,
    shader_id: AssetId,
    shader_asset: MaterialShader,
    blue_tex_id: AssetId,
    green_tex_id: AssetId,
    red_instance_key: &'static str,
    tint_instance_key: &'static str,
    cov_instance_key: &'static str,
    tex_instance_key: &'static str,
}

fn solid_atex(rgba: [u8; 4]) -> Vec<u8> {
    let mut bytes = b"ATEX".to_vec();
    for val in [acacia_image::ATEX_VERSION, 2, 2, ImageFormat::Rgba8.stable_id(), 1, 16] {
        bytes.extend_from_slice(&val.to_le_bytes());
    }
    for _ in 0..4 {
        bytes.extend_from_slice(&rgba);
    }
    bytes
}

fn compile_fixture(gpu: &GpuDevice) -> MaterialFixture {
    let backend = match gpu.backend().id {
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        other => panic!("unsupported backend {other:?}"),
    };
    let project = [ProjectShaderSource {
        surface: None,
        library_key: "project://custom_ui_material".to_string(),
        virtual_path: "assets/shaders/custom_ui_material.wgsl".to_string(),
        source: MaterialInputs::new(
            1,
            false,
            [
                ("tint", MaterialInputType::Vec4),
                ("mix_amount", MaterialInputType::Float),
                ("use_coverage", MaterialInputType::Float),
                ("use_tex", MaterialInputType::Float),
                ("tex", MaterialInputType::Texture2D),
            ],
            ["tex_sampler"],
        )
        .unwrap()
        .declare_after(CUSTOM_SHADER_WGSL),
    }];
    let (library, built) = build_player_shader_library(
        &[
            ("acacia-render", acacia_render::shader_registry::SHARED_VARIANT_SETS),
            ("acacia-ui-paint", acacia_ui_paint::shader_registry::VARIANT_SETS),
        ],
        &project,
        &[],
        &[backend],
        None,
        &|| false,
    )
    .expect("compile player shader library with custom UI material");
    let wgsl_asset = built[0].asset.clone().expect("custom UI shader asset");
    let wgsl_id = AssetId::new();
    let shader_id = AssetId::new();
    let blue_tex_id = AssetId::new();
    let green_tex_id = AssetId::new();

    let shader_asset = MaterialShader {
        schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
        shader: acacia_core::AssetRef::new(wgsl_id),
        abi_digest: [1; 32],
        interface_digest: [2; 32],
        descriptor_digest: [3; 32],
        uniform_size: 32,
        uniform_visibility: ShaderStages::FRAGMENT,
        properties: vec![
            MaterialProperty::uniform("tint", MaterialPropertyKind::Color, 0, Value::Color(Color::WHITE)),
            MaterialProperty::uniform("mix_amount", MaterialPropertyKind::Float, 16, Value::Float(0.0)),
            MaterialProperty::uniform("use_coverage", MaterialPropertyKind::Float, 20, Value::Float(0.0)),
            MaterialProperty::uniform("use_tex", MaterialPropertyKind::Float, 24, Value::Float(0.0)),
            MaterialProperty::texture_binding(
                "tex",
                blue_tex_id,
                MaterialTextureBinding {
                    binding: 1,
                    sampler_binding: 2,
                    visibility: ShaderStages::FRAGMENT,
                    color_space: TextureColorSpace::Linear,
                },
            ),
        ],
        samplers: vec![MaterialSampler {
            name: "tex_sampler".to_string(),
            binding: 2,
            visibility: ShaderStages::FRAGMENT,
            state: TextureSampler::default(),
        }],
        render: acacia_render::material::MaterialShaderRender::Passes {
            passes: vec![MaterialPass {
                name: "ui".to_string(),
                tag: MaterialPassTag::UI,
                vertex_entry: "vs_main".to_string(),
                fragment_entry: Some("fs_main".to_string()),
                cull: MaterialCullMode::None,
                front_face: Default::default(),
                depth_compare: CompareFunction::LessEqual,
                depth_write: false,
                blend: MaterialBlendMode::Premultiplied,
            }],
        },
    };
    MaterialFixture {
        library: Arc::new(library),
        wgsl_id,
        wgsl_asset,
        shader_id,
        shader_asset,
        blue_tex_id,
        green_tex_id,
        red_instance_key: "assets/fx_red.mat",
        tint_instance_key: "assets/fx_tint.mat",
        cov_instance_key: "assets/fx_cov.mat",
        tex_instance_key: "assets/fx_tex.mat",
    }
}

fn instance_words(tint: [f32; 4], mix_amount: f32, use_coverage: f32, use_tex: f32) -> Vec<u32> {
    vec![
        tint[0].to_bits(),
        tint[1].to_bits(),
        tint[2].to_bits(),
        tint[3].to_bits(),
        mix_amount.to_bits(),
        use_coverage.to_bits(),
        use_tex.to_bits(),
        0,
    ]
}

fn populate_assets(server: &mut AssetServer, fixture: &MaterialFixture) {
    server.register_loader(ShaderLoader);
    server.register_loader(MaterialShaderLoader);
    server.register_loader(MaterialInstanceLoader);

    let wgsl_bytes = acacia_shader::engine::encode_shader(&fixture.wgsl_asset).unwrap();
    let shader_bytes = binary_value::encode(&to_value(&fixture.shader_asset).unwrap()).unwrap();

    let red_id = AssetId::new();
    let tint_id = AssetId::new();
    let cov_id = AssetId::new();
    let tex_mat_id = AssetId::new();
    let encode_inst = |words: Vec<u32>, tex_id: AssetId| {
        let inst = acacia_render::engine::material_instance_from_data(acacia_render::engine::MaterialInstanceData {
            surface: None,
            shader: acacia_core::AssetRef::new(fixture.shader_id),
            shader_descriptor_digest: fixture.shader_asset.descriptor_digest,
            value_digest: [9; 32],
            uniform_words: words,
            textures: vec![MaterialInstanceTexture {
                name: "tex".to_string(),
                binding: 1,
                sampler_binding: 2,
                color_space: TextureColorSpace::Linear,
                texture: acacia_core::AssetRef::new(tex_id),
            }],
        });
        binary_value::encode(&to_value(&inst).unwrap()).unwrap()
    };

    let mut catalog = DevelopmentCatalog::new();
    catalog.register(fixture.wgsl_id, Shader::TYPE_NAME, "fx.shader", None);
    catalog.register(
        fixture.shader_id,
        MaterialShader::TYPE_NAME,
        "fx.shader.acaciadata",
        None,
    );
    catalog.register(
        fixture.blue_tex_id,
        Texture::TYPE_NAME,
        "blue.atex",
        Some("assets/blue.png"),
    );
    catalog.register(
        fixture.green_tex_id,
        Texture::TYPE_NAME,
        "green.atex",
        Some("assets/green.png"),
    );
    catalog.register(
        red_id,
        MaterialInstance::TYPE_NAME,
        "fx_red.acaciadata",
        Some(fixture.red_instance_key),
    );
    catalog.register(
        tint_id,
        MaterialInstance::TYPE_NAME,
        "fx_tint.acaciadata",
        Some(fixture.tint_instance_key),
    );
    catalog.register(
        cov_id,
        MaterialInstance::TYPE_NAME,
        "fx_cov.acaciadata",
        Some(fixture.cov_instance_key),
    );
    catalog.register(
        tex_mat_id,
        MaterialInstance::TYPE_NAME,
        "fx_tex.acaciadata",
        Some(fixture.tex_instance_key),
    );

    let mut provider = MemoryProvider::new();
    provider.insert(fixture.wgsl_id, wgsl_bytes);
    provider.insert(fixture.shader_id, shader_bytes);
    provider.insert(fixture.blue_tex_id, solid_atex([0, 0, 255, 255]));
    provider.insert(fixture.green_tex_id, solid_atex([0, 255, 0, 255]));
    provider.insert(
        red_id,
        encode_inst(instance_words([1.0, 0.0, 0.0, 1.0], 0.0, 0.0, 0.0), fixture.blue_tex_id),
    );
    let tint = TINT.map(|channel| f32::from(channel) / 255.0);
    provider.insert(
        tint_id,
        encode_inst(instance_words(tint, 0.0, 0.0, 0.0), fixture.blue_tex_id),
    );
    provider.insert(
        cov_id,
        encode_inst(instance_words([1.0, 0.0, 0.0, 1.0], 0.0, 1.0, 0.0), fixture.blue_tex_id),
    );
    provider.insert(
        tex_mat_id,
        encode_inst(instance_words([0.0; 4], 0.0, 0.0, 1.0), fixture.blue_tex_id),
    );

    server.add_catalog(catalog);
    server.add_provider(provider);

    let _ = server.load::<Shader>(fixture.wgsl_id);
    let _ = server.load::<MaterialShader>(fixture.shader_id);
    let _ = server.load::<Texture>(fixture.blue_tex_id);
    let _ = server.load::<Texture>(fixture.green_tex_id);
    let instances = [red_id, tint_id, cov_id, tex_mat_id].map(|id| server.load::<MaterialInstance>(id));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        server.process_dependencies();
        if !server.has_loads_in_flight() && instances.iter().all(|instance| instance.get().is_some()) {
            break;
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::yield_now();
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    assert!(instances.iter().all(|instance| instance.get().is_some()));
}

fn setup_app(gpu: &GpuDevice, fixture: &MaterialFixture, html: &str) -> (App, acacia_core::Entity) {
    setup_app_with_motion(gpu, fixture, html, None)
}

fn setup_app_with_motion(
    gpu: &GpuDevice,
    fixture: &MaterialFixture,
    html: &str,
    motion_host: Option<&'static dyn acacia_ui_api::motion::UIMotionHost>,
) -> (App, acacia_core::Entity) {
    let mut app = App::new();
    app.add_plugin(UIPlugin);
    if let Some(host) = motion_host {
        app.world
            .insert_resource(acacia_ui_api::motion::UIMotionPort::new(host));
    }
    app.world.insert_resource(gpu.clone());
    app.world
        .insert_resource(ShaderVariantCache::new(Arc::clone(&fixture.library)));
    app.world.insert_resource(RenderTargetSettings {
        ldr_format: TextureFormat::Rgba8Unorm,
        ..Default::default()
    });
    app.world.insert_resource(WindowState {
        width: SIZE,
        height: SIZE,
        scale_factor: 1.0,
        ..Default::default()
    });
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    app.world.insert_resource(UIGpuBuffers::new());
    populate_assets(&mut app.world.resource_mut::<AssetServer>(), fixture);

    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_document("custom-material.html", html, &manifest).unwrap();
    let bytes = acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&compiled)).unwrap();
    let doc_id = AssetId::new();
    let doc_handle = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<acacia_node::NodeAsset>(doc_id, &bytes);
    let canvas = app.world.spawn();
    app.world.add_component(
        canvas,
        UICanvas::default()
            .with_document_id_handle(doc_handle)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::splat(SIZE as f32))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(1.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(false)
            .with_face_camera(false)
            .with_clock(Some(acacia_core::ClockId::GAME)),
    );
    app.update();
    acacia_ui_paint::ui_gpu_upload_system(&mut app.world);
    (app, canvas)
}

fn render_overlay(gpu: &GpuDevice, world: &World) -> Vec<u8> {
    render_prepared(
        gpu,
        world,
        &AcaciaUIOverlayFeature,
        TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        [SIZE; 2],
    )
}

fn element_id(world: &World, canvas: Entity, id: &str) -> Entity {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle(world, id)
        .unwrap()
}

#[test]
fn material_instance_renders_writes_properties_applies_opacity_and_clips() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let fixture = compile_fixture(&gpu);
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
        #clipper { position: absolute; left: 0; top: 0; width: 40px; height: 40px; overflow: hidden; }
        #fx {
            position: absolute; left: 0; top: 0; width: 56px; height: 56px;
            -acacia-material: url("assets/fx_red.mat");
        }
        #fx.green { -acacia-material-mix_amount: 1.0; }
        #fx.half { opacity: 0.5; }
    </style></head><body><div id="clipper"><div id="fx"></div></div></body></html>"#;
    let (mut app, canvas) = setup_app(&gpu, &fixture, html);
    let fx = element_id(&app.world, canvas, "fx");

    // 1. Baked MaterialInstance defaults render pure red inside clip and transparent outside clip.
    let pixels_initial = render_overlay(&gpu, &app.world);
    assert_pixel(&pixels_initial, [16, 16], [255, 0, 0, 255], 1);
    assert_pixel(&pixels_initial, [48, 16], [0, 0, 0, 255], 1);

    // 2. Switching to `.green` switches shader output to green.
    document_from_world(&mut app.world, canvas)
        .get_element(fx)
        .unwrap()
        .class_list()
        .add("green")
        .unwrap();
    app.update();
    acacia_ui_paint::ui_gpu_upload_system(&mut app.world);
    let pixels_green = render_overlay(&gpu, &app.world);
    assert_pixel(&pixels_green, [16, 16], [0, 255, 0, 255], 1);
    assert_pixel(&pixels_green, [48, 16], [0, 0, 0, 255], 1);

    // 3. Removing `.green` restores red default, and adding `.half` applies opacity=0.5 once.
    {
        let doc = document_from_world(&mut app.world, canvas);
        let el = doc.get_element(fx).unwrap();
        el.class_list().remove("green").unwrap();
        el.class_list().add("half").unwrap();
    }
    app.update();
    acacia_ui_paint::ui_gpu_upload_system(&mut app.world);
    let pixels_half = render_overlay(&gpu, &app.world);
    assert_pixel(&pixels_half, [16, 16], [128, 0, 0, 255], 2);
}

#[test]
fn a_material_color_draws_what_a_background_of_it_draws() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let fixture = compile_fixture(&gpu);
    // The color of a background, of a material, and of a style over one.
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
        div { position: absolute; top: 0; width: 16px; height: 16px; }
        #background { left: 0; background-color: rgb(230, 120, 60); }
        #material { left: 16px; -acacia-material: url("assets/fx_tint.mat"); }
        #style {
            left: 32px;
            -acacia-material: url("assets/fx_red.mat");
            -acacia-material-tint: rgb(230, 120, 60);
        }
    </style></head><body>
        <div id="background"></div><div id="material"></div><div id="style"></div>
    </body></html>"#;
    let (app, _) = setup_app(&gpu, &fixture, html);
    let pixels = render_overlay(&gpu, &app.world);
    for x in [8, 24, 40] {
        assert_pixel(&pixels, [x, 8], TINT, 1);
    }
}

#[test]
fn material_coverage_masks_shader_and_css_animation_interpolates_property() {
    use acacia_ui_api::motion::{
        UIAnimTarget, UICssPropertyWrite, UIKeyframeTrackInput, UIMotionHost, UIPropertyPort, UIPropertyWriteLayer,
        UITransitionCandidate,
    };
    use std::sync::Mutex;

    struct RecordingHost(&'static Mutex<Vec<UIKeyframeTrackInput>>);
    static RECORDED: Mutex<Vec<UIKeyframeTrackInput>> = Mutex::new(Vec::new());
    static HOST: RecordingHost = RecordingHost(&RECORDED);

    impl UIMotionHost for RecordingHost {
        fn collect_canvas_transition_elements(&self, _world: &World, _canvas: Entity, out: &mut Vec<Entity>) {
            out.clear();
        }
        fn reconcile_element_transitions(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            _element: Entity,
            _reduced_motion: bool,
            _candidates: &[UITransitionCandidate],
        ) {
        }
        fn reconcile_element_animations(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            _element: Entity,
            _reduced_motion: bool,
            inputs: &[UIKeyframeTrackInput],
        ) {
            if !inputs.is_empty() {
                self.0.lock().unwrap().extend(inputs.iter().cloned());
            }
        }
        fn flush_restyled_elements(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            _elements: &[Entity],
        ) {
        }
        fn sync_canvas_clock(&self, _world: &mut World, _canvas: Entity, _clock: acacia_core::ClockId) {}
        fn clear_canvas(&self, _world: &mut World, _canvas: Entity) {}
        fn prune_element(&self, _world: &mut World, _canvas: Entity, _element: Entity) {}
        fn has_moving_tracks(&self, _world: &World, _canvas: Entity) -> bool {
            false
        }
    }

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    *RECORDED.lock().unwrap() = Vec::new();
    let fixture = compile_fixture(&gpu);
    let html = r#"<!DOCTYPE html><html><head><style>
        @keyframes blend {
            from { -acacia-material-mix_amount: 0; }
            to { -acacia-material-mix_amount: 1; }
        }
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
        #cov {
            position: absolute; left: 8px; top: 8px; width: 48px; height: 48px;
            animation: blend 1s linear forwards;
        }
        #inner {
            position: absolute; left: 16px; top: 16px; width: 16px; height: 16px;
            background-color: white;
        }
    </style></head><body><div id="cov"
        style='-acacia-material: url("assets/fx_cov.mat")'><div id="inner"></div></div></body></html>"#;
    let (mut app, canvas) = setup_app_with_motion(&gpu, &fixture, html, Some(&HOST));
    let cov = element_id(&app.world, canvas, "cov");

    let track = {
        let recorded = RECORDED.lock().unwrap();
        let anim = recorded
            .iter()
            .find(|anim| anim.name == "blend")
            .expect("captures @keyframes blend track");
        assert_eq!(anim.tracks.len(), 1);
        anim.tracks[0].clone()
    };
    assert_eq!(track.target, UIAnimTarget::MaterialProperty("mix_amount".into()));

    // Sample at t = 0.5 and apply via UIPropertyPort: `material-mix_amount` = 0.5 mixes
    // red & green -> [188, 188, 0, 255] (sRGB) inside coverage.
    let sampled = track.curve.sample(0.5);
    assert_eq!(sampled, Value::Float(0.5));
    let backend = app.world.resource::<UIPropertyPort>().backend();
    backend.apply_track_writes(
        &mut app.world,
        canvas,
        &[UICssPropertyWrite {
            element: cov,
            target: track.target.clone(),
            layer: UIPropertyWriteLayer::CssAnimation,
            value: Some(sampled),
            moving: true,
            damage: true,
        }],
        &[],
    );
    app.update();
    acacia_ui_paint::ui_gpu_upload_system(&mut app.world);

    let pixels = render_overlay(&gpu, &app.world);
    assert_pixel(&pixels, [12, 12], [0, 0, 0, 255], 1);
    assert_pixel(&pixels, [32, 32], [188, 188, 0, 255], 2);
}

#[test]
fn material_texture_property_samples_default_and_script_override() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let fixture = compile_fixture(&gpu);
    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
        #fx {
            position: absolute; left: 0; top: 0; width: 64px; height: 64px;
            -acacia-material: url("assets/fx_tex.mat");
        }
        #fx.green { -acacia-material-tex: url("assets/green.png"); }
    </style></head><body><div id="fx"></div></body></html>"#;
    let (mut app, canvas) = setup_app(&gpu, &fixture, html);
    let fx = element_id(&app.world, canvas, "fx");

    let blue_pixels = render_overlay(&gpu, &app.world);
    assert_pixel(&blue_pixels, [32, 32], [0, 0, 255, 255], 1);

    document_from_world(&mut app.world, canvas)
        .get_element(fx)
        .unwrap()
        .class_list()
        .add("green")
        .unwrap();
    app.update();
    acacia_ui_paint::ui_gpu_upload_system(&mut app.world);

    let green_pixels = render_overlay(&gpu, &app.world);
    assert_pixel(&green_pixels, [32, 32], [0, 255, 0, 255], 1);
}
