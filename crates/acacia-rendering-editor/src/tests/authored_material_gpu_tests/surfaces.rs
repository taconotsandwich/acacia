//! Project WGSL that a material shader declares as its unlit surface: the
//! viewport and Play draw it with the engine's own surface pass, and an edit
//! replaces its modules only.

use std::collections::BTreeSet;

use acacia_core::AlphaMode;
use acacia_ecs::World;
use acacia_gpu::{GpuShaderModuleId, ShaderModuleStore};
use acacia_material::UnlitPipelineRes;
use acacia_material::surface_variants::SurfaceShaderKind;
use acacia_shader::{ShaderVariantCache, VariantKey};

use super::*;

const SHADER_PATH: &str = "assets/shaders/unlit.wgsl";

const UNLIT_SHADER_TOML: &str = r#"type = "acacia.material.materialshader"
schema = 0
shader = "project://assets/shaders/unlit.wgsl"

[[properties]]
kind = "color"
name = "tint"
default = { color = { r = 0.05, g = 1.0, b = 0.05, a = 1.0 } }

[unlit]
"#;

const UNLIT_INST_TOML: &str = r#"type = "acacia.material.materialinstance"
schema = 0
shader = "project://assets/materials/unlit_shader.acaciadata"
"#;

/// A project whose cube draws with an unlit surface that returns the green
/// tint with its channels swizzled.
struct SurfaceProject {
    project: AuthoredProject,
    shader: AssetId,
    material: AssetId,
}

impl SurfaceProject {
    fn create() -> Self {
        let project = AuthoredProject::create_with(&[
            (SHADER_PATH, &provider("rgb")),
            ("assets/materials/unlit_shader.acaciadata", UNLIT_SHADER_TOML),
            ("assets/materials/unlit_inst.acaciadata", UNLIT_INST_TOML),
        ]);
        let store = project.open_store();
        let id = |path: &str| store.registry().lookup_by_path(path).expect(path).id();
        let shader = id(SHADER_PATH);
        let material = id("assets/materials/unlit_inst.acaciadata");
        Self {
            project,
            shader,
            material,
        }
    }

    fn edit(&mut self, wgsl: &str) {
        std::fs::write(self.project.root.join(SHADER_PATH), wgsl).unwrap();
        self.project.reimport_stale();
    }

    /// The variants the unlit surface passes select.
    fn contract(&self) -> BTreeSet<VariantKey> {
        SurfaceShaderKind::Unlit
            .define_sets()
            .iter()
            .map(|defines| {
                VariantKey::new(
                    format!("project://{}", self.shader),
                    defines.iter().map(|define| (*define).to_owned()).collect(),
                )
            })
            .collect()
    }

    /// The variants of the surface that `world` can draw.
    fn variants(&self, world: &World) -> BTreeSet<VariantKey> {
        let program = format!("project://{}", self.shader);
        world
            .resource::<ShaderVariantCache>()
            .library()
            .iter()
            .filter(|(key, _)| key.shader == program)
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// The modules `world` holds for the surface's variants.
    fn modules(&self, world: &mut World) -> Vec<GpuShaderModuleId> {
        let gpu = world.resource::<GpuDevice>().clone();
        let mut cache = world.remove_resource::<ShaderVariantCache>().unwrap();
        let mut store = world.resource_mut::<ShaderModuleStore>();
        let modules = self
            .contract()
            .iter()
            .map(|key| cache.get_or_create(key, &gpu, &mut store).unwrap())
            .collect();
        world.insert_resource(cache);
        modules
    }
}

fn provider(swizzle: &str) -> String {
    format!(
        "struct Params {{ tint: vec4<f32>, _acacia_alpha_cutoff: f32, _acacia_double_sided: u32 }};\n\
         @group(3) @binding(0) var<uniform> material: Params;\n\
         fn sample_unlit_surface(input: VertexOutput) -> vec4<f32> {{\n\
             return vec4<f32>(material.tint.{swizzle}, 1.0);\n\
         }}\n\
         fn material_alpha_cutoff(input: VertexOutput) -> f32 {{ return material._acacia_alpha_cutoff; }}\n"
    )
}

/// The engine's own opaque unlit pipeline.
fn engine_pipeline(world: &World) -> acacia_gpu::api::RenderPipeline {
    world
        .resource::<UnlitPipelineRes>()
        .builtin()
        .pipeline_for(AlphaMode::Opaque, false)
        .unwrap()
}

#[test]
fn the_viewport_draws_an_authored_surface_and_an_edit_replaces_its_modules_only() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut project = SurfaceProject::create();
    let mut view = build_3d_viewport(gpu, project.material, true);
    view.set_project_import_store(project.project.root.clone(), ImportTarget::editor())
        .unwrap();
    let capture = |view: &mut ViewportRenderer| {
        let pixels = view
            .capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
            .unwrap();
        center_rgb_from_rgba(&pixels, 64, 64)
    };
    assert_green(capture(&mut view), "surface as imported");
    assert_eq!(project.variants(&view.app.world), project.contract());
    let engine = engine_pipeline(&view.app.world);
    let first = project.modules(&mut view.app.world);

    project.edit(&provider("grb"));
    view.refresh_imported_assets(&[project.shader], &[]).unwrap();
    assert_red(capture(&mut view), "surface after an edit");
    assert_eq!(project.variants(&view.app.world), project.contract());
    {
        let modules = view.app.world.resource::<ShaderModuleStore>();
        assert!(first.iter().all(|module| modules.get(*module).is_err()));
    }
    assert_eq!(
        engine_pipeline(&view.app.world),
        engine,
        "the engine's own pipelines survive the swap"
    );

    let second = project.modules(&mut view.app.world);
    project.edit("fn broken( -> !!!");
    view.refresh_imported_assets(&[project.shader], &[]).unwrap();
    assert_red(capture(&mut view), "surface after a broken edit");
    assert_eq!(project.modules(&mut view.app.world), second);

    project.edit(&provider("rbg"));
    view.refresh_imported_assets(&[project.shader], &[]).unwrap();
    assert_blue(capture(&mut view), "surface once fixed");
}

#[test]
fn play_draws_an_authored_surface_and_follows_its_edits() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut project = SurfaceProject::create();
    let mut app = build_3d_app(gpu, true);
    spawn_camera_and_cube(&mut app, project.material);
    for (edit, assert_drawn, label) in [
        (provider("rgb"), assert_green as fn([u8; 3], &str), "Play as imported"),
        (provider("grb"), assert_red, "Play after an edit"),
        ("fn broken( -> !!!".to_owned(), assert_red, "Play after a broken edit"),
        (provider("rbg"), assert_blue, "Play once fixed"),
    ] {
        project.edit(&edit);
        sync_and_mount_play(&mut app, project.project.open_store(), &ImportTarget::editor());
        let frame = project.project.root.join("play.png");
        GPU_PRESENTER.capture(&mut app, 64, 64, &frame).unwrap();
        assert_drawn(center_rgb_from_png(&frame), label);
        assert_eq!(project.variants(&app.world), project.contract(), "{label}");
    }
}
