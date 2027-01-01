use std::collections::BTreeSet;
use std::fs;

use acacia_core::{AssetId, ShaderBackend};
use acacia_render::material::{
    MATERIAL_SHADER_SCHEMA, MaterialPropertyKind, MaterialShader, MaterialShaderDescriptor, MaterialShaderRender,
};
use acacia_shader::{ShaderVariantSet, SurfaceShaderContract, VariantKey};
use acacia_shader_aot::project_shader_abi_digest;

use super::fixtures::{
    TempCacheDir, build_previous_from_output, collect_cache_files, material_shader_input, shader_input,
    standalone_material_shader_descriptor, standalone_surface_wgsl,
};
use crate::{
    CompiledAssetOutput, PreviousProjectMaterialState, ProjectMaterialCompileOutput, ProjectMaterialCompileRequest,
    ProjectMaterialInput, ProjectShaderInput, SurfaceShaderContracts, compile_project_materials,
    project_material_compiler_stamp,
};

const SHARED: &str = r#"struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
"#;
const PASSES: &str = r#"@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    let uv = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    return VertexOutput(vec4<f32>(uv, 0.0, 1.0), uv);
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = surface_color(input.uv);
#ifdef MASKED
    if color.a < 0.5 { discard; }
#endif
    return color;
}
"#;
const BRIGHTER_PASSES: &str = r#"@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    let uv = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    return VertexOutput(vec4<f32>(uv, 0.0, 1.0), uv);
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return surface_color(input.uv) * 2.0;
}
"#;
const ENGINE_ROOT: &str = r#"#import "shared.wgsl"
fn surface_color(uv: vec2<f32>) -> vec4<f32> { return vec4<f32>(uv, 0.0, 1.0); }
#import "passes.wgsl"
"#;
const PBR_SETS: &[&[&str]] = &[&[], &["MASKED"]];
const UNLIT_SETS: &[&[&str]] = &[&[], &["MASKED"], &["FOGGED"]];

const fn engine_set(includes: &'static [(&'static str, &'static str)]) -> ShaderVariantSet {
    ShaderVariantSet {
        name: "test_surface",
        root_path: "root.wgsl",
        root_source: ENGINE_ROOT,
        includes,
        define_sets: UNLIT_SETS,
    }
}

const ENGINE: ShaderVariantSet = engine_set(&[("shared.wgsl", SHARED), ("passes.wgsl", PASSES)]);
const BRIGHTER_ENGINE: ShaderVariantSet = engine_set(&[("shared.wgsl", SHARED), ("passes.wgsl", BRIGHTER_PASSES)]);

const PBR: SurfaceShaderContract = SurfaceShaderContract {
    trusted: ENGINE,
    root_imports: &["shared.wgsl"],
    pass_import: "passes.wgsl",
    define_sets: PBR_SETS,
    reserved_variants: &[ENGINE],
};
const CONTRACTS: SurfaceShaderContracts = SurfaceShaderContracts {
    pbr: PBR,
    unlit: SurfaceShaderContract {
        define_sets: UNLIT_SETS,
        ..PBR
    },
};
const BRIGHTER_CONTRACTS: SurfaceShaderContracts = SurfaceShaderContracts {
    pbr: SurfaceShaderContract {
        trusted: BRIGHTER_ENGINE,
        ..PBR
    },
    unlit: CONTRACTS.unlit,
};

fn surface_wgsl(color: &str) -> String {
    format!(
        r#"fn surface_color(uv: vec2<f32>) -> vec4<f32> {{ return {color}; }}
"#
    )
}

fn surface_descriptor(shader: AssetId, kind: &str) -> MaterialShaderDescriptor {
    let mut descriptor = serde_json::json!({
        "schema": MATERIAL_SHADER_SCHEMA,
        "shader": shader,
        "properties": [{
            "kind": "color",
            "name": "tint",
            "default": {"color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}
        }],
        "samplers": [],
    });
    descriptor[kind] = serde_json::json!({});
    serde_json::from_value(descriptor).unwrap()
}

/// One surface shader and the material shader that declares it.
struct Project {
    shader_id: AssetId,
    material_id: AssetId,
    shaders: Vec<ProjectShaderInput>,
    materials: Vec<ProjectMaterialInput>,
}

impl Project {
    fn new(kind: &str) -> Self {
        let shader_id = AssetId::new();
        let material_id = AssetId::new();
        Self {
            shader_id,
            material_id,
            shaders: vec![shader_input(
                shader_id,
                "assets/surface.wgsl",
                surface_wgsl("material.tint"),
            )],
            materials: vec![material_shader_input(
                material_id,
                "assets/surface.acaciadata",
                &surface_descriptor(shader_id, kind),
            )],
        }
    }

    fn with_source(&self, source: String) -> Self {
        Self {
            shaders: vec![shader_input(self.shader_id, "assets/surface.wgsl", source)],
            materials: self.materials.clone(),
            ..*self
        }
    }

    fn compile(
        &self,
        cache: &TempCacheDir,
        backends: &[ShaderBackend],
        contracts: Option<SurfaceShaderContracts>,
        previous: &PreviousProjectMaterialState,
    ) -> ProjectMaterialCompileOutput {
        compile_project_materials(&ProjectMaterialCompileRequest {
            cache_dir: cache.path(),
            backends,
            allow_compute: false,
            include_editor_only: true,
            isolate_failures: true,
            surface_contracts: contracts,
            shaders: &self.shaders,
            material_shaders: &self.materials,
            material_instances: &[],
            previous,
            deadline: None,
            should_cancel: &|| false,
        })
        .unwrap()
    }

    fn compile_new(&self, cache: &TempCacheDir, backends: &[ShaderBackend]) -> ProjectMaterialCompileOutput {
        self.compile(
            cache,
            backends,
            Some(CONTRACTS),
            &PreviousProjectMaterialState::default(),
        )
    }

    fn previous(&self, output: &ProjectMaterialCompileOutput) -> PreviousProjectMaterialState {
        build_previous_from_output(output, &[self.shader_id], &[self.material_id], &[])
    }

    fn material(&self, output: &ProjectMaterialCompileOutput) -> MaterialShader {
        let CompiledAssetOutput::Ready { bytes, .. } = &output.outputs[&self.material_id] else {
            panic!("material must be ready: {:?}", output.outputs[&self.material_id]);
        };
        acacia_binary::from_value(acacia_binary::binary_value::decode(bytes).unwrap()).unwrap()
    }
}

fn variant_defines(output: &ProjectMaterialCompileOutput) -> Vec<Vec<String>> {
    output
        .shader_library
        .iter()
        .map(|(key, _)| key.defines.iter().cloned().collect())
        .collect()
}

fn failure(output: &ProjectMaterialCompileOutput, id: AssetId) -> (&str, bool) {
    match &output.outputs[&id] {
        CompiledAssetOutput::Failed {
            message,
            keep_last_good,
            ..
        } => (message, *keep_last_good),
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn a_surface_bakes_the_variants_of_the_kind_its_material_declares() {
    let cache = TempCacheDir::new("surface-kinds");
    let backends = [ShaderBackend::Wgpu, ShaderBackend::Ash];

    let pbr = Project::new("pbr");
    let output = pbr.compile_new(&cache, &backends);
    assert_eq!(variant_defines(&output), [vec![], vec!["MASKED".to_owned()]]);
    assert_eq!(output.stats.shader_backend_compiles, 4);
    assert_eq!(output.stats.shader_backend_cache_hits, 0);
    for (key, package) in output.shader_library.iter() {
        assert_eq!(key.shader, format!("project://{}", pbr.shader_id));
        assert_eq!(package.artifacts().len(), 2);
    }
    let CompiledAssetOutput::Ready { bytes, .. } = &output.outputs[&pbr.shader_id] else {
        panic!("surface must be ready: {:?}", output.outputs[&pbr.shader_id]);
    };
    let shader = acacia_shader::engine::decode_shader(bytes).unwrap();
    assert!(acacia_shader::engine::shader_key(&shader).defines.is_empty());
    let material = pbr.material(&output);
    assert!(matches!(material.render, MaterialShaderRender::Pbr { .. }));
    assert_ne!(material.abi_digest, project_shader_abi_digest());

    let unlit = Project::new("unlit");
    let output = unlit.compile_new(&cache, &backends);
    assert_eq!(
        variant_defines(&output),
        [vec![], vec!["FOGGED".to_owned()], vec!["MASKED".to_owned()]]
    );
    assert_ne!(unlit.material(&output).abi_digest, material.abi_digest);
}

#[test]
fn cached_variants_are_reused_one_by_one() {
    let cache = TempCacheDir::new("surface-reuse");
    let project = Project::new("pbr");
    let wgpu = project.compile_new(&cache, &[ShaderBackend::Wgpu]);
    assert_eq!(wgpu.stats.shader_backend_compiles, 2);

    let both = [ShaderBackend::Wgpu, ShaderBackend::Ash];
    let first = project.compile_new(&cache, &both);
    assert_eq!(first.stats.shader_backend_compiles, 2);
    assert_eq!(first.stats.shader_backend_cache_hits, 2);
    let second = project.compile_new(&cache, &both);
    assert_eq!(second.stats.shader_backend_compiles, 0);
    assert_eq!(second.stats.shader_backend_cache_hits, 4);
    assert_eq!(second.outputs, first.outputs);
    let library = first.shader_library.encode().unwrap();
    assert_eq!(second.shader_library.encode().unwrap(), library);

    let mut files = Vec::new();
    collect_cache_files(cache.path(), &mut files);
    let mut recompiled = 0;
    for file in files {
        fs::remove_file(&file).unwrap();
        let output = project.compile_new(&cache, &both);
        recompiled += output.stats.shader_backend_compiles;
        assert_eq!(
            output.stats.shader_backend_compiles + output.stats.shader_backend_cache_hits,
            4
        );
        assert_eq!(output.outputs, first.outputs);
        assert_eq!(output.shader_library.encode().unwrap(), library);
    }
    assert_eq!(recompiled, 4);

    let edited = project
        .with_source(surface_wgsl("material.tint * uv.x"))
        .compile_new(&cache, &both);
    assert_eq!(edited.stats.shader_backend_compiles, 4);
}

#[test]
fn an_engine_pass_change_rebuilds_surfaces_and_drops_their_last_good_materials() {
    let cache = TempCacheDir::new("surface-contract");
    let backends = [ShaderBackend::Wgpu];
    let project = Project::new("pbr");
    let first = project.compile_new(&cache, &backends);
    let none = PreviousProjectMaterialState::default();
    let second = project.compile(&cache, &backends, Some(BRIGHTER_CONTRACTS), &none);
    assert_ne!(second.compilation_stamp, first.compilation_stamp);
    assert_eq!(second.stats.shader_backend_compiles, 2);
    assert_eq!(second.stats.material_shader_compiles, 1);
    assert_ne!(
        project.material(&second).abi_digest,
        project.material(&first).abi_digest
    );

    let mut broken = project.with_source(surface_wgsl("material.tint"));
    let mut descriptor = surface_descriptor(project.shader_id, "pbr");
    descriptor.properties[0].name = "missing".into();
    broken.materials = vec![material_shader_input(
        project.material_id,
        "assets/surface.acaciadata",
        &descriptor,
    )];
    let previous = project.previous(&first);
    let same_passes = broken.compile(&cache, &backends, Some(CONTRACTS), &previous);
    assert!(failure(&same_passes, project.material_id).1);
    let new_passes = broken.compile(&cache, &backends, Some(BRIGHTER_CONTRACTS), &previous);
    assert!(!failure(&new_passes, project.material_id).1);
}

#[test]
fn a_broken_surface_keeps_its_last_good_only_with_every_variant() {
    let cache = TempCacheDir::new("surface-last-good");
    let backends = [ShaderBackend::Wgpu];
    let project = Project::new("pbr");
    let good = project.compile_new(&cache, &backends);
    let broken = project.with_source(surface_wgsl("missing_function()"));
    let previous = project.previous(&good);

    let kept = broken.compile(&cache, &backends, Some(CONTRACTS), &previous);
    let (message, keep_last_good) = failure(&kept, project.shader_id);
    assert!(message.contains("assets/surface.wgsl:"), "{message}");
    assert!(message.contains("missing_function"), "{message}");
    assert!(keep_last_good);
    assert_eq!(
        kept.shader_library.encode().unwrap(),
        good.shader_library.encode().unwrap()
    );

    let masked = VariantKey::new(
        format!("project://{}", project.shader_id),
        BTreeSet::from(["MASKED".to_owned()]),
    );
    let mut incomplete = previous.clone();
    let packages = &mut incomplete.shaders.get_mut(&project.shader_id).unwrap().packages;
    let package = packages.remove(&masked).unwrap();
    let dropped = broken.compile(&cache, &backends, Some(CONTRACTS), &incomplete);
    assert!(!failure(&dropped, project.shader_id).1);
    assert!(dropped.shader_library.is_empty());

    let packages = &mut incomplete.shaders.get_mut(&project.shader_id).unwrap().packages;
    let fogged = VariantKey::new(masked.shader, BTreeSet::from(["FOGGED".to_owned()]));
    packages.insert(fogged, package);
    let other_variants = broken.compile(&cache, &backends, Some(CONTRACTS), &incomplete);
    assert!(!failure(&other_variants, project.shader_id).1);
    assert!(other_variants.shader_library.is_empty());
}

#[test]
fn a_surface_without_one_valid_contract_fails_without_last_good() {
    let cache = TempCacheDir::new("surface-no-contract");
    let backends = [ShaderBackend::Wgpu];
    let mut project = Project::new("pbr");
    let previous = project.previous(&project.compile_new(&cache, &backends));

    let missing = project.compile(&cache, &backends, None, &previous);
    let (message, keep_last_good) = failure(&missing, project.shader_id);
    assert!(
        message.contains("requires the 'acacia-rendering3d' engine package"),
        "{message}"
    );
    assert!(!keep_last_good);
    assert!(!failure(&missing, project.material_id).1);
    assert!(missing.shader_library.is_empty());

    project.materials.push(material_shader_input(
        AssetId::new(),
        "assets/other.acaciadata",
        &surface_descriptor(project.shader_id, "unlit"),
    ));
    let conflicting = project.compile(&cache, &backends, Some(CONTRACTS), &previous);
    let (message, keep_last_good) = failure(&conflicting, project.shader_id);
    assert!(message.contains("declared as both PBR and unlit"), "{message}");
    assert!(!keep_last_good);

    project.materials.pop();
    project.materials.push(material_shader_input(
        AssetId::new(),
        "assets/other.acaciadata",
        &surface_descriptor(project.shader_id, "pbr"),
    ));
    let shared = project.compile(&cache, &backends, Some(CONTRACTS), &previous);
    assert!(matches!(
        shared.outputs[&project.shader_id],
        CompiledAssetOutput::Ready { .. }
    ));
}

#[test]
fn a_property_cannot_claim_an_engine_owned_field() {
    let cache = TempCacheDir::new("surface-claimed-field");
    let mut project = Project::new("pbr");
    let mut descriptor = surface_descriptor(project.shader_id, "pbr");
    descriptor.properties[0].shader_name = Some("_acacia_double_sided".into());
    project.materials = vec![material_shader_input(
        project.material_id,
        "assets/surface.acaciadata",
        &descriptor,
    )];
    let output = project.compile_new(&cache, &[ShaderBackend::Wgpu]);
    let (message, _) = failure(&output, project.material_id);
    assert!(message.contains("engine-owned"), "{message}");
}

#[test]
fn explicit_pass_shaders_need_no_contract() {
    let cache = TempCacheDir::new("surface-explicit-passes");
    let mut project = Project::new("pbr");
    project.shaders = vec![shader_input(
        project.shader_id,
        "assets/surface.wgsl",
        standalone_surface_wgsl(),
    )];
    project.materials = vec![material_shader_input(
        project.material_id,
        "assets/surface.acaciadata",
        &standalone_material_shader_descriptor(project.shader_id),
    )];
    let none = PreviousProjectMaterialState::default();
    let output = project.compile(&cache, &[ShaderBackend::Wgpu], None, &none);
    assert_eq!(output.shader_library.len(), 1);
    assert_eq!(project.material(&output).abi_digest, project_shader_abi_digest());
}

#[test]
fn a_surface_that_declares_an_input_fails_before_anything_is_cached() {
    let cache = TempCacheDir::new("surface-authored-input");
    let project = Project::new("pbr");
    let source = format!(
        "{}#ifdef MASKED\n@group(3) @binding(1) var extra: sampler;\n#endif\n",
        surface_wgsl("material.tint")
    );
    let output = project.with_source(source).compile_new(&cache, &[ShaderBackend::Wgpu]);
    let (message, _) = failure(&output, project.shader_id);
    assert!(
        message.contains("'extra'") && message.contains("[assets/surface.wgsl:3]"),
        "{message}"
    );
    assert!(output.shader_library.is_empty());
    let mut files = Vec::new();
    collect_cache_files(cache.path(), &mut files);
    assert!(files.is_empty(), "{files:?}");
}

/// `tint` and a float named `extra`, listed in either order.
fn two_property_descriptor(shader: AssetId, extra_first: bool) -> MaterialShaderDescriptor {
    let mut descriptor = surface_descriptor(shader, "pbr");
    let mut extra = descriptor.properties[0].clone();
    extra.name = "extra".into();
    extra.kind = MaterialPropertyKind::Float;
    extra.default = None;
    descriptor.properties.insert(if extra_first { 0 } else { 1 }, extra);
    descriptor
}

#[test]
fn material_shaders_of_one_file_list_the_same_inputs_in_any_order() {
    let cache = TempCacheDir::new("surface-shared-inputs");
    let other_id = AssetId::new();
    let mut project = Project::new("pbr").with_source(surface_wgsl("material.tint * material.extra"));
    let input = |id, path, extra_first| {
        material_shader_input(id, path, &two_property_descriptor(project.shader_id, extra_first))
    };
    project.materials = vec![
        input(project.material_id, "assets/surface.acaciadata", false),
        input(other_id, "assets/other.acaciadata", true),
    ];
    let output = project.compile_new(&cache, &[ShaderBackend::Wgpu]);
    for id in [project.shader_id, project.material_id, other_id] {
        assert!(
            matches!(output.outputs[&id], CompiledAssetOutput::Ready { .. }),
            "{:?}",
            output.outputs[&id]
        );
    }

    project.materials[1] = material_shader_input(
        other_id,
        "assets/other.acaciadata",
        &surface_descriptor(project.shader_id, "pbr"),
    );
    let output = project.compile_new(&cache, &[ShaderBackend::Wgpu]);
    let (message, _) = failure(&output, project.shader_id);
    assert!(
        message.contains("'assets/surface.acaciadata'")
            && message.contains("'assets/other.acaciadata'")
            && message.contains("list different properties"),
        "{message}"
    );
}

#[test]
fn a_file_a_surface_imports_reads_the_surface_inputs() {
    let cache = TempCacheDir::new("surface-import-inputs");
    let include_id = AssetId::new();
    let mut project =
        Project::new("pbr").with_source(format!("#import \"tint.wgsl\"\n{}", surface_wgsl("read_tint()")));
    project.shaders.push(shader_input(
        include_id,
        "assets/tint.wgsl",
        "fn read_tint() -> vec4<f32> { return material.tint; }\n",
    ));
    let output = project.compile_new(&cache, &[ShaderBackend::Wgpu]);
    assert!(
        matches!(output.outputs[&include_id], CompiledAssetOutput::BuildOnly { .. }),
        "{:?}",
        output.outputs[&include_id]
    );
    assert!(matches!(
        output.outputs[&project.shader_id],
        CompiledAssetOutput::Ready { .. }
    ));
}

#[test]
fn the_stamp_covers_the_surface_contracts() {
    let stamp = |contracts: Option<SurfaceShaderContracts>| {
        project_material_compiler_stamp(&[ShaderBackend::Wgpu], false, false, contracts.as_ref(), &[]).unwrap()
    };
    let base = stamp(Some(CONTRACTS));
    assert_eq!(base, stamp(Some(CONTRACTS)));
    assert_ne!(base, stamp(None));

    let pbr = |pbr| SurfaceShaderContracts { pbr, ..CONTRACTS };
    let trusted = |trusted| pbr(SurfaceShaderContract { trusted, ..PBR });
    for changed in [
        SurfaceShaderContracts {
            unlit: CONTRACTS.pbr,
            ..CONTRACTS
        },
        trusted(ShaderVariantSet {
            name: "other",
            ..ENGINE
        }),
        trusted(ShaderVariantSet {
            root_path: "other.wgsl",
            ..ENGINE
        }),
        trusted(ShaderVariantSet {
            root_source: "",
            ..ENGINE
        }),
        trusted(BRIGHTER_ENGINE),
        trusted(ShaderVariantSet {
            define_sets: PBR_SETS,
            ..ENGINE
        }),
        pbr(SurfaceShaderContract {
            root_imports: &[],
            ..PBR
        }),
        pbr(SurfaceShaderContract {
            pass_import: "other.wgsl",
            ..PBR
        }),
        pbr(SurfaceShaderContract {
            define_sets: UNLIT_SETS,
            ..PBR
        }),
        pbr(SurfaceShaderContract {
            reserved_variants: &[],
            ..PBR
        }),
    ] {
        assert_ne!(base, stamp(Some(changed)), "{changed:?}");
    }
}
