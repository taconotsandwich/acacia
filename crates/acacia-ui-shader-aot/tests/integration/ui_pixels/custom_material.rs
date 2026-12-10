use std::sync::Arc;

use acacia_app::App;
use acacia_binary::{binary_value, to_value};
use acacia_core::{Asset, AssetId, Color, CompareFunction, ShaderBackend, TextureColorSpace};
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_image::{ImageFormat, Texture};
use acacia_loader::{AssetServer, DevelopmentCatalog, MemoryProvider};
use acacia_render::RenderTargetSettings;
use acacia_render::material::{
    MaterialBlendMode, MaterialCullMode, MaterialInstance, MaterialInstanceLoader, MaterialInstanceTexture,
    MaterialPass, MaterialPassPhase, MaterialProperty, MaterialPropertyKind, MaterialSampler, MaterialShader,
    MaterialShaderLoader, MaterialTextureBinding, TextureSampler,
};
use acacia_rhi::{ShaderStages, TextureFormat};
use acacia_shader::{Shader, ShaderLibrary, ShaderLoader, ShaderVariantCache};
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};
use acacia_ui::UiPlugin;
use acacia_ui_api::{UiElementId, UiPropertyValue, UiPropertyValueData, UiValue, UiValueData};
use acacia_ui_mount::UiDocumentStore;
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use acacia_ui_paint::UiGpuBuffers;
use acacia_ui_paint::feature::UiOverlayFeature;
use acacia_ui_script::UiPresentationCommands;
use acacia_value::Value;
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use super::{CanvasMode, SIZE, assert_pixel, render_prepared};

const CUSTOM_SHADER_WGSL: &str = r#"
#import "@acacia/ui/material.wgsl"

struct CustomParams {
    tint: vec4<f32>,
    mix_amount: f32,
    use_coverage: f32,
    use_tex: f32,
    _pad0: f32,
};

@group(1) @binding(0)
var<uniform> params: CustomParams;

@group(1) @binding(1)
var tex: texture_2d<f32>;

@group(1) @binding(2)
var tex_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> AcaciaUiVertexOutput {
    return acacia_ui_vertex(vertex_index);
}

@fragment
fn fs_main(input: AcaciaUiVertexOutput) -> @location(0) vec4<f32> {
    var base = mix(params.tint, vec4<f32>(0.0, 1.0, 0.0, 1.0), clamp(params.mix_amount, 0.0, 1.0));
    if (params.use_tex > 0.5) {
        base = textureSampleLevel(tex, tex_sampler, input.uv, 0.0);
    }
    if (params.use_coverage > 0.5) {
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
    cov_instance_key: &'static str,
    tex_instance_key: &'static str,
}

fn solid_atex(rgba: [u8; 4]) -> Vec<u8> {
    let mut bytes = b"ATEX".to_vec();
    for val in [1u32, 2, 2, ImageFormat::Rgba8.stable_id(), 1, 16] {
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
        library_key: "project://custom_ui_material".to_string(),
        virtual_path: "assets/shaders/custom_ui_material.wgsl".to_string(),
        source: CUSTOM_SHADER_WGSL.to_string(),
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
        passes: vec![MaterialPass {
            name: "ui".to_string(),
            phase: MaterialPassPhase::Ui,
            vertex_entry: "vs_main".to_string(),
            fragment_entry: Some("fs_main".to_string()),
            cull: MaterialCullMode::None,
            front_face: Default::default(),
            depth_compare: CompareFunction::LessEqual,
            depth_write: false,
            blend: MaterialBlendMode::Premultiplied,
        }],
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

    let wgsl_bytes = fixture.wgsl_asset.encode().unwrap();
    let shader_bytes = binary_value::encode(&to_value(&fixture.shader_asset).unwrap()).unwrap();

    let red_id = AssetId::new();
    let cov_id = AssetId::new();
    let tex_mat_id = AssetId::new();
    let encode_inst = |words: Vec<u32>, tex_id: AssetId| {
        let inst = MaterialInstance {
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
        };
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
    let h1 = server.load::<MaterialInstance>(red_id);
    let h2 = server.load::<MaterialInstance>(cov_id);
    let h3 = server.load::<MaterialInstance>(tex_mat_id);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        server.process_dependencies();
        if !server.has_loads_in_flight() && h1.get().is_some() && h2.get().is_some() && h3.get().is_some() {
            break;
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::yield_now();
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    assert!(h1.get().is_some() && h2.get().is_some() && h3.get().is_some());
}

fn setup_app(gpu: &GpuDevice, fixture: &MaterialFixture, html: &str) -> (App, acacia_core::Entity) {
    setup_app_with_motion(gpu, fixture, html, None)
}

fn setup_app_with_motion(
    gpu: &GpuDevice,
    fixture: &MaterialFixture,
    html: &str,
    motion_host: Option<&'static dyn acacia_ui_api::motion::UiMotionHost>,
) -> (App, acacia_core::Entity) {
    let mut app = App::new();
    app.add_plugin(UiPlugin);
    if let Some(host) = motion_host {
        app.world
            .insert_resource(acacia_ui_api::motion::UiMotionPort::new(host));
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
    app.world.insert_resource(acacia_app::Time::new());
    app.world.insert_resource(UiGpuBuffers::new());
    populate_assets(app.world.resource_mut::<AssetServer>(), fixture);

    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let compiled = acacia_ui_compiler::compile_ui_document("custom-material.html", html, &manifest).unwrap();
    let doc_id = AssetId::new();
    let doc_handle = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<acacia_ui_core::CompiledUiDocument>(doc_id, &compiled.to_bytes());
    let canvas = app.world.spawn();
    app.world.add_component(
        canvas,
        UICanvas {
            document: doc_handle,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [SIZE as f32; 2],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: Some(acacia_core::ClockId::GAME),
        },
    );
    app.update();
    acacia_ui_paint::ui_gpu_upload_system(&mut app.world);
    (app, canvas)
}

fn render_overlay(gpu: &GpuDevice, world: &World) -> Vec<u8> {
    render_prepared(
        gpu,
        world,
        &UiOverlayFeature,
        TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        [SIZE; 2],
    )
}

fn element_id(world: &World, canvas: acacia_core::Entity, id: &str) -> UiElementId {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle(id)
        .unwrap()
}

#[test]
fn material_instance_renders_writes_properties_applies_opacity_and_clips() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let fixture = compile_fixture(&gpu);
    let html = r#"<html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
        #clipper { position: absolute; left: 0; top: 0; width: 40px; height: 40px; overflow: hidden; }
        #fx { position: absolute; left: 0; top: 0; width: 56px; height: 56px; }
    </style></head><body><div id="clipper"><div id="fx"
        style='-acacia-material: url("assets/fx_red.mat")'></div></div></body></html>"#;
    let (mut app, canvas) = setup_app(&gpu, &fixture, html);
    let fx = element_id(&app.world, canvas, "fx");

    // 1. Baked MaterialInstance defaults render pure red inside clip and transparent outside clip.
    let pixels_initial = render_overlay(&gpu, &app.world);
    assert_pixel(&pixels_initial, [16, 16], [255, 0, 0, 255], 1);
    assert_pixel(&pixels_initial, [48, 16], [0, 0, 0, 255], 1);

    // 2. Script write to `mix_amount` switches shader output to green.
    app.world
        .resource_mut::<UiPresentationCommands>()
        .set_material_property(fx, "mix_amount", UiValue::new(UiValueData::Number(1.0)));
    app.update();
    acacia_ui_paint::ui_gpu_upload_system(&mut app.world);
    let pixels_green = render_overlay(&gpu, &app.world);
    assert_pixel(&pixels_green, [16, 16], [0, 255, 0, 255], 1);
    assert_pixel(&pixels_green, [48, 16], [0, 0, 0, 255], 1);

    // 3. Clearing `mix_amount` restores red default, and setting opacity=0.5 applies once.
    {
        let cmds = app.world.resource_mut::<UiPresentationCommands>();
        cmds.clear_material_property(fx, "mix_amount");
        cmds.set(
            fx,
            acacia_ui_style::longhand_id("opacity").unwrap(),
            UiPropertyValue::new(UiPropertyValueData::Number(0.5)),
        );
    }
    app.update();
    acacia_ui_paint::ui_gpu_upload_system(&mut app.world);
    let pixels_half = render_overlay(&gpu, &app.world);
    assert_pixel(&pixels_half, [16, 16], [128, 0, 0, 255], 2);
}

#[test]
fn material_coverage_masks_shader_and_css_animation_interpolates_property() {
    use acacia_ui_api::motion::{
        UiAnimTarget, UiCssPropertyWrite, UiKeyframeTrackInput, UiMotionHost, UiPropertyPort, UiPropertyWriteLayer,
        UiTransitionCandidate,
    };
    use std::sync::Mutex;

    struct RecordingHost(&'static Mutex<Vec<UiKeyframeTrackInput>>);
    static RECORDED: Mutex<Vec<UiKeyframeTrackInput>> = Mutex::new(Vec::new());
    static HOST: RecordingHost = RecordingHost(&RECORDED);

    impl UiMotionHost for RecordingHost {
        fn collect_canvas_transition_elements(
            &self,
            _world: &World,
            _canvas: acacia_core::Entity,
            out: &mut Vec<UiElementId>,
        ) {
            out.clear();
        }
        fn reconcile_element_transitions(
            &self,
            _world: &mut World,
            _canvas: acacia_core::Entity,
            _clock: acacia_core::ClockId,
            _element: UiElementId,
            _reduced_motion: bool,
            _suppressed: &[UiAnimTarget],
            _candidates: &[UiTransitionCandidate],
        ) {
        }
        fn reconcile_element_animations(
            &self,
            _world: &mut World,
            _canvas: acacia_core::Entity,
            _clock: acacia_core::ClockId,
            _element: UiElementId,
            _reduced_motion: bool,
            inputs: &[UiKeyframeTrackInput],
        ) {
            if !inputs.is_empty() {
                self.0.lock().unwrap().extend(inputs.iter().cloned());
            }
        }
        fn flush_restyled_elements(
            &self,
            _world: &mut World,
            _canvas: acacia_core::Entity,
            _clock: acacia_core::ClockId,
            _elements: &[UiElementId],
        ) {
        }
        fn sync_canvas_clock(&self, _world: &mut World, _canvas: acacia_core::Entity, _clock: acacia_core::ClockId) {}
        fn clear_canvas(&self, _world: &mut World, _canvas: acacia_core::Entity) {}
        fn prune_element(&self, _world: &mut World, _canvas: acacia_core::Entity, _element: UiElementId) {}
        fn has_moving_tracks(&self, _world: &World, _canvas: acacia_core::Entity) -> bool {
            false
        }
        fn set_timeline_override(
            &self,
            _world: &mut World,
            _canvas: acacia_core::Entity,
            _element: UiElementId,
            _target: &UiAnimTarget,
            _active: bool,
        ) {
        }
    }

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    *RECORDED.lock().unwrap() = Vec::new();
    let fixture = compile_fixture(&gpu);
    let html = r#"<html><head><style>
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
    assert_eq!(track.target, UiAnimTarget::MaterialProperty("mix_amount".into()));

    // Sample at t = 0.5 and apply via UiPropertyPort: `material-mix_amount` = 0.5 mixes
    // red & green -> [188, 188, 0, 255] (sRGB) inside coverage.
    let sampled = track.curve.sample(0.5);
    assert_eq!(sampled, Value::Float(0.5));
    let backend = app.world.resource::<UiPropertyPort>().backend();
    backend.apply_track_writes(
        &mut app.world,
        canvas,
        &[UiCssPropertyWrite {
            element: cov,
            target: track.target.clone(),
            layer: UiPropertyWriteLayer::CssAnimation,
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
    let html = r#"<html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
        #fx { position: absolute; left: 0; top: 0; width: 64px; height: 64px; }
    </style></head><body><div id="fx" style='-acacia-material: url("assets/fx_tex.mat")'></div></body></html>"#;
    let (mut app, canvas) = setup_app(&gpu, &fixture, html);
    let fx = element_id(&app.world, canvas, "fx");

    let blue_pixels = render_overlay(&gpu, &app.world);
    assert_pixel(&blue_pixels, [32, 32], [0, 0, 255, 255], 1);

    app.world
        .resource_mut::<UiPresentationCommands>()
        .set_material_property(fx, "tex", UiValue::asset(fixture.green_tex_id.uuid().into_bytes()));
    app.update();
    acacia_ui_paint::ui_gpu_upload_system(&mut app.world);

    let green_pixels = render_overlay(&gpu, &app.world);
    assert_pixel(&green_pixels, [32, 32], [0, 255, 0, 255], 1);
}
