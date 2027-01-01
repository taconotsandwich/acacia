use super::*;

#[test]
fn gpu_presenter_present_propagates_missing_frame_target_error() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let ring = Arc::new(
        FrameRing::create(
            &temp.path().join("present.ring"),
            acacia_editor_play::FrameDescriptor::new(1, 16, 16).unwrap(),
            FrameStorage::Memory,
        )
        .unwrap(),
    );
    let slots = FrameSlots::Memory(MemorySlots::new(&gpu, &ring).unwrap());
    let mut world = World::new();
    world.insert_resource(Presenter {
        ring,
        slots,
        drawn: false,
    });
    let error = GPU_PRESENTER.present(&mut world).unwrap_err();
    assert!(error.to_string().contains("no frame target"), "{error}");
}

#[test]
fn gpu_presenter_device_propagates_manifest_graphics_error() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("authored-gpu-test.acaprj"), "not = [valid").unwrap();
    let result = GPU_PRESENTER.device(temp.path(), PlayAdapter::Project);
    let Err(error) = result else {
        panic!("malformed project manifest must fail presenter device creation");
    };
    assert!(
        error
            .to_string()
            .contains("failed to load project manifest for graphics"),
        "{error}"
    );
}

#[test]
fn gpu_slots_import_rejects_mismatched_shared_memory_count() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let ring = Arc::new(
        FrameRing::create(
            &temp.path().join("slots.ring"),
            acacia_editor_play::FrameDescriptor::new(1, 16, 16).unwrap(),
            FrameStorage::Memory,
        )
        .unwrap(),
    );
    let err = match GpuSlots::import(
        &gpu,
        &ring,
        Some(SharedFrameSlots {
            descriptor: ring.descriptor(),
            memories: Vec::new(),
        }),
    ) {
        Ok(_) => panic!("mismatched memory count must fail"),
        Err(err) => err,
    };
    assert!(
        matches!(err, PlayError::FramesNotShared(ref message) if message.contains("0 textures")),
        "{err}"
    );
}

#[test]
fn open_reuses_frame_target_when_ring_size_matches_and_recreates_on_resize() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let same_path = temp.path().join("same.ring");
    let resized_path = temp.path().join("resized.ring");
    let same_descriptor = acacia_editor_play::FrameDescriptor::new(1, 16, 16).unwrap();
    let resized_descriptor = acacia_editor_play::FrameDescriptor::new(1, 32, 32).unwrap();
    let ring = Arc::new(FrameRing::create(&same_path, same_descriptor, FrameStorage::Memory).unwrap());
    let _resized_ring = FrameRing::create(&resized_path, resized_descriptor, FrameStorage::Memory).unwrap();

    let mut world = World::new();
    let mut textures = TextureStore::default();
    let initial = FrameTargetDescriptor::game_view(16, 16)
        .with_debug_readback()
        .create(&gpu, &mut textures);
    let initial_texture = initial.texture;
    let initial_slots = FrameSlots::Memory(MemorySlots::new(&gpu, &ring).unwrap());
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(initial);
    world.insert_resource(Presenter {
        ring,
        slots: initial_slots,
        drawn: true,
    });

    assert!(
        open(
            &mut world,
            &PresentTarget {
                ring_path: same_path,
                descriptor: same_descriptor,
                scale: 1.0,
            },
            &mut None,
        )
        .unwrap()
    );
    assert_eq!(world.resource::<FrameTarget>().texture, initial_texture);
    assert!(world.resource::<Presenter>().drawn);

    assert!(
        open(
            &mut world,
            &PresentTarget {
                ring_path: resized_path,
                descriptor: resized_descriptor,
                scale: 1.0,
            },
            &mut None,
        )
        .unwrap()
    );
    let target = world.resource::<FrameTarget>();
    assert_eq!((target.width, target.height), (32, 32));
    assert!(!world.resource::<Presenter>().drawn);
}

#[test]
fn memory_slots_publish_pixels_asynchronously_and_drop_when_all_slots_busy() {
    use acacia_gpu::api::TexelCopyTextureInfo;
    use acacia_rhi::{
        BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
        TextureUsages,
    };

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let ring_path = temp.path().join("memory-async.ring");
    let descriptor = acacia_editor_play::FrameDescriptor::new(1, 8, 4).unwrap();
    let reader = FrameRing::create(&ring_path, descriptor, FrameStorage::Memory).unwrap();
    let writer = Arc::new(FrameRing::open(&ring_path, descriptor).unwrap());
    let slots = MemorySlots::new(&gpu, &writer).unwrap();

    let mut textures = TextureStore::default();
    let source_id = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 8,
                height: 4,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        )
        .with_label("memory_slots_test_source"),
    );
    let texture = textures.texture(source_id).unwrap();
    let pattern_row: Vec<u8> = (0..8u8).flat_map(|x| [x.wrapping_mul(17), 0x42, 0x9a, 0xff]).collect();
    let mut upload = vec![0u8; (descriptor.row_stride() * 4) as usize];
    for row in 0..4usize {
        let start = row * descriptor.row_stride() as usize;
        upload[start..start + pattern_row.len()].copy_from_slice(&pattern_row);
    }
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &upload,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(descriptor.row_stride()),
            rows_per_image: Some(4),
        },
        Extent3d {
            width: 8,
            height: 4,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();

    slots.set_all_busy_for_test(true);
    slots.copy(&gpu, &writer, texture).unwrap();
    slots.flush();
    assert_eq!(
        reader.newest_sequence(),
        0,
        "busy readback slots must drop non-blockingly"
    );

    slots.set_all_busy_for_test(false);
    slots.copy(&gpu, &writer, texture).unwrap();
    slots.flush();
    let frame = reader.begin_read(0).expect("flushed memory frame must be Ready");
    assert_eq!(frame.sequence(), 1);
    assert_eq!(&frame.bytes()[..pattern_row.len()], pattern_row.as_slice());
}

#[cfg(all(feature = "rendering3d-test-support", feature = "import-worker-fixtures"))]
mod authored_material_gpu_tests {
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use acacia_app::App;
    use acacia_asset::{ImportTarget, ProjectImportStore};
    use acacia_core::engine::ToScript;
    use acacia_core::{AssetId, Quaternion, Vector3};
    use acacia_ecs::{Transform3D, WorldTransform3D};
    use acacia_editor::session::EditorSession;
    use acacia_editor::viewport::ViewportSurfaceKind;
    use acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT;
    use acacia_gpu::{GpuDevice, PipelineCache, TextureStore, read_texture_rgba8};
    use acacia_loader::{AssetServer, Handle, RendererManifest};
    use acacia_material::AuthoredMaterialStore;
    use acacia_mesh::{Mesh, cube_mesh};
    use acacia_render::frame_target::FrameTargetDescriptor;
    use acacia_render::{AcaciaRenderer, CameraClearMode, ScreenSize};
    use acacia_render3d::{Camera3D, MaterialId, MeshFilter, MeshRenderer};
    use acacia_runtime::{OffscreenScreen, PlayerComposition, PlayerGraphics, PlayerOutput};
    use glam::Quat;

    use super::GPU_PRESENTER;
    use crate::viewport::ViewportRenderer;

    mod surfaces;

    struct WarningCapture {
        warnings: Arc<Mutex<Vec<String>>>,
    }

    struct MessageVisitor {
        message: String,
    }

    impl tracing::field::Visit for MessageVisitor {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "message" {
                self.message.push_str(value);
            }
        }

        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                use std::fmt::Write;
                let _ = write!(&mut self.message, "{value:?}");
            }
        }
    }

    impl tracing::Subscriber for WarningCapture {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= tracing::Level::WARN
        }

        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            if *event.metadata().level() > tracing::Level::WARN {
                return;
            }
            let mut visitor = MessageVisitor { message: String::new() };
            event.record(&mut visitor);
            self.warnings
                .lock()
                .expect("warning capture lock poisoned")
                .push(visitor.message);
        }

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}
    }

    fn capture_warnings<T>(operation: impl FnOnce() -> T) -> (T, Vec<String>) {
        let warnings = Arc::new(Mutex::new(Vec::new()));
        let subscriber = WarningCapture {
            warnings: Arc::clone(&warnings),
        };
        let result = acacia_tracing_test_support::with_subscriber(subscriber, operation);
        let captured = warnings.lock().expect("warning capture lock poisoned").clone();
        (result, captured)
    }

    const SURFACE_WGSL: &str = r#"#import "@acacia/render/surface.wgsl"
#import "palette.wgsl"

struct MaterialParams {
    tint: vec4<f32>,
};

@group(3) @binding(0)
var<uniform> material: MaterialParams;

@vertex
fn vs_main(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {
    return acacia_surface_vertex(input, instance_index);
}

@fragment
fn fs_main(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(authored_color() * material.tint.rgb, 1.0);
}
"#;

    const MATERIAL_SHADER_TOML: &str = r#"type = "acacia.material.materialshader"
schema = 0
shader = "project://assets/shaders/surface.wgsl"
samplers = []

[[properties]]
kind = "color"
name = "tint"
default = { color = { r = 1.0, g = 1.0, b = 1.0, a = 1.0 } }

[[passes]]
name = "surface"
vertex_entry = "vs_main"
fragment_entry = "fs_main"
"#;

    const BROKEN_SHADER_TOML: &str = r#"type = "acacia.material.materialshader"
schema = 0
shader = "project://assets/shaders/broken.wgsl"
samplers = []

[[passes]]
name = "surface"
vertex_entry = "vs_main"
fragment_entry = "fs_main"
"#;

    const BROKEN_INST_TOML: &str = r#"type = "acacia.material.materialinstance"
schema = 0
shader = "project://assets/materials/broken_shader.acaciadata"
"#;

    fn palette_wgsl(rgb: [f32; 3]) -> String {
        format!(
            "fn authored_color() -> vec3<f32> {{ return vec3<f32>({}, {}, {}); }}\n",
            rgb[0], rgb[1], rgb[2]
        )
    }

    fn material_instance_toml(tint: [f32; 4]) -> String {
        format!(
            r#"type = "acacia.material.materialinstance"
schema = 0
shader = "project://assets/materials/surface_shader.acaciadata"

[properties]
tint = {{ color = {{ r = {}, g = {}, b = {}, a = {} }} }}
"#,
            tint[0], tint[1], tint[2], tint[3]
        )
    }

    struct AuthoredProject {
        _temp: tempfile::TempDir,
        root: std::path::PathBuf,
        session: EditorSession,
        instance_id: AssetId,
        broken_instance_id: AssetId,
    }

    impl AuthoredProject {
        fn create() -> Self {
            Self::create_with(&[])
        }

        /// The project with `files` beside its own, each a path in the
        /// project and its text.
        fn create_with(files: &[(&str, &str)]) -> Self {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().canonicalize().unwrap();
            std::fs::create_dir_all(root.join("assets/shaders")).unwrap();
            std::fs::create_dir_all(root.join("assets/materials")).unwrap();
            std::fs::write(
                root.join("authored-gpu-test.acaprj"),
                "[project]\nversion = \"0.1.0\"\n\
                 [engine]\nversion = \"0.1.0\"\n\
                 [engine.packages]\nenabled = [\"acacia-rendering3d\"]\n",
            )
            .unwrap();
            // Palette yellow * tint (0.05, 1.0, 1.0) = bright green.
            std::fs::write(root.join("assets/shaders/palette.wgsl"), palette_wgsl([1.0, 1.0, 0.05])).unwrap();
            std::fs::write(root.join("assets/shaders/surface.wgsl"), SURFACE_WGSL).unwrap();
            std::fs::write(
                root.join("assets/materials/surface_shader.acaciadata"),
                MATERIAL_SHADER_TOML,
            )
            .unwrap();
            std::fs::write(
                root.join("assets/materials/surface_inst.acaciadata"),
                material_instance_toml([0.05, 1.0, 1.0, 1.0]),
            )
            .unwrap();
            std::fs::write(root.join("assets/shaders/broken.wgsl"), "fn broken( -> !!!").unwrap();
            std::fs::write(
                root.join("assets/materials/broken_shader.acaciadata"),
                BROKEN_SHADER_TOML,
            )
            .unwrap();
            std::fs::write(root.join("assets/materials/broken_inst.acaciadata"), BROKEN_INST_TOML).unwrap();
            for (path, text) in files {
                std::fs::write(root.join(path), text).unwrap();
            }

            crate::initialize_editor_registry();
            let worker = acacia_editor::project::fixture_worker_executable();
            let (session, _) = EditorSession::open_project(&root, Some(&worker)).unwrap();
            let store = ProjectImportStore::open(&root).unwrap();
            let instance_id = store
                .registry()
                .lookup_by_path("assets/materials/surface_inst.acaciadata")
                .expect("surface_inst registered")
                .id();
            let broken_instance_id = store
                .registry()
                .lookup_by_path("assets/materials/broken_inst.acaciadata")
                .expect("broken_inst registered")
                .id();
            Self {
                _temp: temp,
                root,
                session,
                instance_id,
                broken_instance_id,
            }
        }

        fn open_store(&self) -> Arc<ProjectImportStore> {
            Arc::new(ProjectImportStore::open(&self.root).unwrap())
        }

        fn reimport_stale(&mut self) {
            let result = self.session.reimport_stale_assets();
            assert!(
                result.error_kind.is_none(),
                "reimport_stale_assets failed ({:?}): {}",
                result.error_kind,
                result.message
            );
        }
    }

    fn build_3d_app(gpu: GpuDevice, wait_for_pipelines: bool) -> App {
        let packages = ["acacia-core", "acacia-rendering", "acacia-post", "acacia-rendering3d"]
            .map(str::to_owned)
            .to_vec();
        let composition = PlayerComposition::new(
            packages,
            RendererManifest::default(),
            PlayerOutput::Offscreen(OffscreenScreen {
                width: 64,
                height: 64,
                scale_factor: 1.0,
                focused: true,
            }),
        );
        let mut app = App::new();
        app.add_plugins(acacia_app::DefaultPlugins);
        composition
            .add_plugins(
                &mut app,
                PlayerGraphics::Device {
                    device: gpu.with_pipeline_waiting(wait_for_pipelines),
                    shaders: acacia_editor_shaders::editor_shader_library(),
                },
            )
            .unwrap();
        app.add_resource(ScreenSize::new(64, 64));
        let _ = app
            .world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing");
        composition.apply_renderers(&mut app).unwrap();
        app
    }

    fn spawn_camera_and_cube(app: &mut App, material_id: AssetId) -> acacia_core::Entity {
        app.world.register_component::<Transform3D>("Transform3D");
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        app.world.register_component::<Camera3D>("Camera3D");
        app.world.register_component::<MeshFilter>("MeshFilter");
        app.world.register_component::<MeshRenderer>("MeshRenderer");

        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            Camera3D::default()
                .with_clear_mode(CameraClearMode::SolidColor)
                .with_clear_color([0.05, 0.05, 0.08, 1.0]),
        );
        let camera_rotation = Quat::from_rotation_y(std::f32::consts::PI);
        app.world.add_component(
            camera,
            Transform3D::identity()
                .with_local_position(Vector3::new(0.0, 0.0, 2.5))
                .with_local_rotation(camera_rotation.to_script())
                .with_local_scale(Vector3::ONE),
        );
        app.world.add_component(
            camera,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::new(0.0, 0.0, 2.5))
                .with_local_rotation(camera_rotation.to_script())
                .with_local_scale(Vector3::ONE)
                .to_world(),
        );

        let mesh = Handle::<Mesh>::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&mesh);
        acacia_loader::engine::handle_set_loaded(&mesh, cube_mesh());
        let cube = app.world.spawn();
        app.world
            .add_component(cube, acacia_render3d::engine::mesh_filter_from_handle(mesh));
        app.world.add_component(
            cube,
            MeshRenderer::default().with_material(MaterialId(material_id).into()),
        );
        app.world.add_component(
            cube,
            Transform3D::identity()
                .with_local_position(Vector3::ZERO)
                .with_local_rotation(Quaternion::IDENTITY)
                .with_local_scale(Vector3::splat(2.0)),
        );
        app.world.add_component(
            cube,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::ZERO)
                .with_local_rotation(Quaternion::IDENTITY)
                .with_local_scale(Vector3::splat(2.0))
                .to_world(),
        );
        cube
    }

    fn build_3d_viewport(gpu: GpuDevice, material_id: AssetId, wait_for_pipelines: bool) -> ViewportRenderer {
        let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu.clone());
        let mut app = build_3d_app(gpu, wait_for_pipelines);
        app.add_plugin(acacia_app::ProfilerPlugin);
        spawn_camera_and_cube(&mut app, material_id);
        let target = crate::viewport::display::create_frame_target(&mut app.world, 64, 64);
        crate::viewport::display::sync_display_resources(&mut app.world, 64, 64, 1.0);
        renderer.app = app;
        renderer.target = target;
        renderer
    }

    fn read_viewport_target_rgb(renderer: &ViewportRenderer) -> [u8; 3] {
        let gpu = renderer.app.world.resource::<GpuDevice>();
        let textures = renderer.app.world.resource::<TextureStore>();
        let texture = textures.texture(renderer.target.texture).unwrap();
        let pixels = pollster::block_on(read_texture_rgba8(
            &gpu,
            texture,
            renderer.target.width,
            renderer.target.height,
        ));
        center_rgb_from_rgba(&pixels, renderer.target.width, renderer.target.height)
    }

    fn assert_no_gpu_ready_warnings(warnings: &[String], label: &str) {
        let gpu_ready_warnings: Vec<&String> = warnings
            .iter()
            .filter(|message| message.contains("not GPU-ready"))
            .collect();
        assert!(
            gpu_ready_warnings.is_empty(),
            "{label}: unexpected not GPU-ready warning(s): {gpu_ready_warnings:?}"
        );
    }

    fn center_rgb_from_png(path: &Path) -> [u8; 3] {
        let img = image::open(path).unwrap().to_rgba8();
        let px = img.get_pixel(img.width() / 2, img.height() / 2);
        [px[0], px[1], px[2]]
    }

    fn center_rgb_from_rgba(pixels: &[u8], width: u32, height: u32) -> [u8; 3] {
        let idx = (((height / 2) * width + (width / 2)) * 4) as usize;
        [pixels[idx], pixels[idx + 1], pixels[idx + 2]]
    }

    fn assert_green(rgb: [u8; 3], label: &str) {
        assert!(
            rgb[1] > 140 && rgb[1] > rgb[0].saturating_add(80) && rgb[1] > rgb[2].saturating_add(80),
            "{label}: expected green authored material render, got RGB {rgb:?}"
        );
    }

    fn assert_red(rgb: [u8; 3], label: &str) {
        assert!(
            rgb[0] > 140 && rgb[0] > rgb[1].saturating_add(80) && rgb[0] > rgb[2].saturating_add(80),
            "{label}: expected red authored material render, got RGB {rgb:?}"
        );
    }

    fn assert_blue(rgb: [u8; 3], label: &str) {
        assert!(
            rgb[2] > 140 && rgb[2] > rgb[0].saturating_add(80) && rgb[2] > rgb[1].saturating_add(80),
            "{label}: expected blue authored material render, got RGB {rgb:?}"
        );
    }

    fn sync_and_mount_play(app: &mut App, store: Arc<ProjectImportStore>, target: &ImportTarget) {
        acacia_loader::development::mount_project_imports(
            &mut app.world.resource_mut::<AssetServer>(),
            store.clone(),
            target.clone(),
        )
        .unwrap();
        GPU_PRESENTER
            .sync_project_shaders(&mut app.world, &store, target)
            .unwrap();
    }

    #[test]
    fn play_renders_authored_material_from_compiled_library_and_follows_edits() {
        let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
            return;
        };
        let mut project = AuthoredProject::create();
        let target = ImportTarget::editor();
        let mut app = build_3d_app(gpu, true);
        let cube = spawn_camera_and_cube(&mut app, project.instance_id);

        sync_and_mount_play(&mut app, project.open_store(), &target);
        let green_out = project.root.join("play_green.png");
        GPU_PRESENTER.capture(&mut app, 64, 64, &green_out).unwrap();
        assert!(
            app.world
                .resource::<AuthoredMaterialStore>()
                .contains(MaterialId(project.instance_id)),
            "AuthoredMaterialStore must contain the mounted material instance"
        );
        assert_green(center_rgb_from_png(&green_out), "Play initial");

        // Edit MaterialInstance tint: yellow palette * magenta tint = red.
        std::fs::write(
            project.root.join("assets/materials/surface_inst.acaciadata"),
            material_instance_toml([1.0, 0.05, 1.0, 1.0]),
        )
        .unwrap();
        project.reimport_stale();
        sync_and_mount_play(&mut app, project.open_store(), &target);
        let red_out = project.root.join("play_red.png");
        GPU_PRESENTER.capture(&mut app, 64, 64, &red_out).unwrap();
        assert_red(center_rgb_from_png(&red_out), "Play after MaterialInstance edit");

        // Edit #imported palette.wgsl to blue: blue palette * magenta tint = blue.
        std::fs::write(
            project.root.join("assets/shaders/palette.wgsl"),
            palette_wgsl([0.05, 0.1, 1.0]),
        )
        .unwrap();
        project.reimport_stale();
        sync_and_mount_play(&mut app, project.open_store(), &target);
        let blue_out = project.root.join("play_blue.png");
        GPU_PRESENTER.capture(&mut app, 64, 64, &blue_out).unwrap();
        assert_blue(center_rgb_from_png(&blue_out), "Play after #import WGSL edit");

        // Regression typo in palette.wgsl keeps rendering last compatible good output (blue).
        std::fs::write(project.root.join("assets/shaders/palette.wgsl"), "fn broken( -> !!!").unwrap();
        project.reimport_stale();
        sync_and_mount_play(&mut app, project.open_store(), &target);
        let last_good_out = project.root.join("play_last_good.png");
        GPU_PRESENTER.capture(&mut app, 64, 64, &last_good_out).unwrap();
        assert_blue(
            center_rgb_from_png(&last_good_out),
            "Play keeps last_good on regression",
        );

        // First-time failing asset (no last_good) draws nothing (flat clear color, not white).
        app.world
            .get_component_mut::<MeshRenderer>(cube)
            .unwrap()
            .set_material(MaterialId(project.broken_instance_id).into());
        let broken_out = project.root.join("play_broken.png");
        GPU_PRESENTER.capture(&mut app, 64, 64, &broken_out).unwrap();
        let broken_rgb = center_rgb_from_png(&broken_out);
        assert!(
            broken_rgb[0] < 100 && broken_rgb[1] < 100 && broken_rgb[2] < 120,
            "first-time compile failure must draw nothing (clear color), got RGB {broken_rgb:?}"
        );
    }

    #[test]
    fn viewport_world_view_and_asset_preview_render_authored_material_and_follow_edits() {
        let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
            return;
        };
        let mut project = AuthoredProject::create();
        let target = ImportTarget::editor();
        let mut world_view = build_3d_viewport(gpu.clone(), project.instance_id, true);
        let mut asset_preview = build_3d_viewport(gpu, project.instance_id, true);

        world_view
            .set_project_import_store(project.root.clone(), target.clone())
            .unwrap();
        asset_preview
            .set_project_import_store(project.root.clone(), target)
            .unwrap();

        let world_green = world_view
            .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
            .unwrap();
        let preview_green = asset_preview
            .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
            .unwrap();
        assert_green(center_rgb_from_rgba(&world_green, 64, 64), "World View initial");
        assert_green(center_rgb_from_rgba(&preview_green, 64, 64), "Asset Preview initial");

        // Edit MaterialInstance tint -> red.
        std::fs::write(
            project.root.join("assets/materials/surface_inst.acaciadata"),
            material_instance_toml([1.0, 0.05, 1.0, 1.0]),
        )
        .unwrap();
        project.reimport_stale();
        world_view.refresh_imported_assets(&[project.instance_id], &[]).unwrap();
        asset_preview
            .refresh_imported_assets(&[project.instance_id], &[])
            .unwrap();
        let world_red = world_view
            .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
            .unwrap();
        let preview_red = asset_preview
            .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
            .unwrap();
        assert_red(
            center_rgb_from_rgba(&world_red, 64, 64),
            "World View after MaterialInstance edit",
        );
        assert_red(
            center_rgb_from_rgba(&preview_red, 64, 64),
            "Asset Preview after MaterialInstance edit",
        );

        // Edit #imported palette.wgsl -> blue. Only palette.wgsl is reported as changed;
        // syncing the compiled shader library invalidates the dependent surface shader module.
        std::fs::write(
            project.root.join("assets/shaders/palette.wgsl"),
            palette_wgsl([0.05, 0.1, 1.0]),
        )
        .unwrap();
        project.reimport_stale();
        let store = project.open_store();
        let palette_id = store
            .registry()
            .lookup_by_path("assets/shaders/palette.wgsl")
            .unwrap()
            .id();
        world_view.refresh_imported_assets(&[palette_id], &[]).unwrap();
        asset_preview.refresh_imported_assets(&[palette_id], &[]).unwrap();
        let world_blue = world_view
            .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
            .unwrap();
        let preview_blue = asset_preview
            .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
            .unwrap();
        assert_blue(
            center_rgb_from_rgba(&world_blue, 64, 64),
            "World View after #import WGSL edit",
        );
        assert_blue(
            center_rgb_from_rgba(&preview_blue, 64, 64),
            "Asset Preview after #import WGSL edit",
        );
    }

    #[derive(Default)]
    struct PrepareCounter(usize);

    impl acacia_ecs::Resource for PrepareCounter {}

    fn count_prepare(world: &mut acacia_ecs::World) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        world.resource_mut::<PrepareCounter>().0 += 1;
        Ok(())
    }

    #[test]
    fn viewport_shader_swap_warms_pipelines_for_very_next_frame() {
        let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
            return;
        };
        let mut project = AuthoredProject::create();
        let target = ImportTarget::editor();
        let mut world_view = build_3d_viewport(gpu, project.instance_id, false);
        world_view.app.world.insert_resource(PrepareCounter::default());
        acacia_node::ScenePreparers::register(&mut world_view.app.world, count_prepare);

        // First swap on a populated world warms the authored material for its very first frame.
        let ((initial_rgb, initial_pending), initial_warnings) = capture_warnings(|| {
            world_view
                .set_project_import_store(project.root.clone(), target)
                .unwrap();
            let pending_before = PipelineCache::pending_lookups_on_thread();
            world_view
                .render_to_target(ViewportSurfaceKind::EditorWorld, world_view.target.clone())
                .unwrap();
            let pending_after = PipelineCache::pending_lookups_on_thread();
            (read_viewport_target_rgb(&world_view), pending_after - pending_before)
        });
        assert_no_gpu_ready_warnings(&initial_warnings, "Viewport first frame after initial swap");
        assert_eq!(initial_pending, 0);
        assert_green(initial_rgb, "Viewport first frame after initial swap");
        let prepares_after_initial = world_view.app.world.resource::<PrepareCounter>().0;
        assert!(prepares_after_initial >= 1);

        // Refreshing when the shader library did not change skips scene preparation.
        world_view.refresh_imported_assets(&[], &[]).unwrap();
        assert_eq!(
            world_view.app.world.resource::<PrepareCounter>().0,
            prepares_after_initial,
            "unchanged shader library refresh must skip scene preparation"
        );

        // Edit #imported palette.wgsl -> blue and swap the shader library.
        std::fs::write(
            project.root.join("assets/shaders/palette.wgsl"),
            palette_wgsl([0.05, 0.1, 1.0]),
        )
        .unwrap();
        project.reimport_stale();
        let store = project.open_store();
        let palette_id = store
            .registry()
            .lookup_by_path("assets/shaders/palette.wgsl")
            .unwrap()
            .id();

        let ((rgb, pending_delta), warnings) = capture_warnings(|| {
            world_view.refresh_imported_assets(&[palette_id], &[]).unwrap();
            let pending_before = PipelineCache::pending_lookups_on_thread();
            world_view
                .render_to_target(ViewportSurfaceKind::EditorWorld, world_view.target.clone())
                .unwrap();
            let pending_after = PipelineCache::pending_lookups_on_thread();
            (read_viewport_target_rgb(&world_view), pending_after - pending_before)
        });

        assert_no_gpu_ready_warnings(&warnings, "Viewport very next frame after shader swap");
        assert_eq!(
            pending_delta, 0,
            "Viewport very next frame after shader swap must not trigger pending pipeline lookups"
        );
        assert_eq!(
            world_view.app.world.resource::<PrepareCounter>().0,
            prepares_after_initial + 1,
            "changed shader library swap must run scene preparation once"
        );
        assert_blue(rgb, "Viewport very next frame after shader swap");
    }

    #[test]
    fn play_shader_swap_warms_pipelines_for_very_next_frame() {
        let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
            return;
        };
        let mut project = AuthoredProject::create();
        let target = ImportTarget::editor();
        let mut app = build_3d_app(gpu.clone(), false);
        let _cube = spawn_camera_and_cube(&mut app, project.instance_id);
        let frame_target = {
            let mut textures = app.world.resource_mut::<TextureStore>();
            FrameTargetDescriptor::game_view(64, 64)
                .with_debug_readback()
                .create(&gpu, &mut textures)
        };
        app.world.insert_resource(frame_target);
        app.world.insert_resource(PrepareCounter::default());
        acacia_node::ScenePreparers::register(&mut app.world, count_prepare);

        // First swap on a populated world warms the authored material for its very first frame.
        let green_out = project.root.join("play_bg_green.png");
        let ((initial_rgb, initial_pending), initial_warnings) = capture_warnings(|| {
            sync_and_mount_play(&mut app, project.open_store(), &target);
            let pending_before = PipelineCache::pending_lookups_on_thread();
            app.update();
            let pending_after = PipelineCache::pending_lookups_on_thread();
            crate::offscreen_render::save_frame_target(&app.world, &green_out).unwrap();
            (center_rgb_from_png(&green_out), pending_after - pending_before)
        });
        assert_no_gpu_ready_warnings(&initial_warnings, "Play first frame after initial swap");
        assert_eq!(initial_pending, 0);
        assert_green(initial_rgb, "Play first frame after initial swap");
        let prepares_after_initial = app.world.resource::<PrepareCounter>().0;
        assert!(prepares_after_initial >= 1);

        // Syncing an unchanged shader library skips scene preparation.
        sync_and_mount_play(&mut app, project.open_store(), &target);
        assert_eq!(
            app.world.resource::<PrepareCounter>().0,
            prepares_after_initial,
            "unchanged Play shader sync must skip scene preparation"
        );

        // Edit #imported palette.wgsl -> blue and swap the shader library through PlayPresenter.
        std::fs::write(
            project.root.join("assets/shaders/palette.wgsl"),
            palette_wgsl([0.05, 0.1, 1.0]),
        )
        .unwrap();
        project.reimport_stale();
        let blue_out = project.root.join("play_bg_blue.png");

        let ((rgb, pending_delta), warnings) = capture_warnings(|| {
            sync_and_mount_play(&mut app, project.open_store(), &target);
            let pending_before = PipelineCache::pending_lookups_on_thread();
            app.update();
            let pending_after = PipelineCache::pending_lookups_on_thread();
            crate::offscreen_render::save_frame_target(&app.world, &blue_out).unwrap();
            (center_rgb_from_png(&blue_out), pending_after - pending_before)
        });

        assert_no_gpu_ready_warnings(&warnings, "Play very next frame after shader swap");
        assert_eq!(
            pending_delta, 0,
            "Play very next frame after shader swap must not trigger pending pipeline lookups"
        );
        assert_eq!(
            app.world.resource::<PrepareCounter>().0,
            prepares_after_initial + 1,
            "changed Play shader sync must run scene preparation once"
        );
        assert_blue(rgb, "Play very next frame after shader swap");
    }
}
