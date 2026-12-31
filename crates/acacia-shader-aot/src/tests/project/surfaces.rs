//! Providers composed against a fixture contract: a shared types module, the
//! provider, and a pass module that calls it.

use acacia_core::ShaderBackend;
use acacia_shader::{ShaderLibrary, ShaderVariantSet, SurfaceShaderContract};

use crate::{ProjectShaderSource, ShaderLibraryBuildError, build_player_shader_library};

const PASSES: &str = r#"@vertex fn vs_main() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }
@fragment fn fs_main() -> @location(0) vec4<f32> { return sample_surface(); }"#;
const TRUSTED: ShaderVariantSet = ShaderVariantSet {
    name: "fixture",
    root_path: "fixture.wgsl",
    root_source: r#"#import "shared/types.wgsl"
fn sample_surface() -> vec4<f32> { return vec4<f32>(0.0); }
#import "shared/passes.wgsl"
"#,
    includes: &[
        ("shared/types.wgsl", "const marker = 1.0;"),
        ("shared/passes.wgsl", PASSES),
    ],
    define_sets: &[&[], &["GPU_DRIVEN_INSTANCING"], &["BINDLESS"]],
};
const TINT: &str = "fn tint() -> vec4<f32> { return vec4<f32>(0.2, 0.4, 0.6, 1.0); }";

fn source() -> ProjectShaderSource {
    ProjectShaderSource {
        surface: Some(SurfaceShaderContract {
            trusted: TRUSTED,
            root_imports: &["shared/types.wgsl"],
            pass_import: "shared/passes.wgsl",
            define_sets: &[&[], &["GPU_DRIVEN_INSTANCING"]],
            reserved_variants: &[TRUSTED],
        }),
        library_key: "project://fixture".into(),
        virtual_path: "assets/surface.wgsl".into(),
        source: r#"#import "shared/tint.wgsl"
struct Params { _acacia_alpha_cutoff: f32, _acacia_double_sided: u32 };
@group(3) @binding(0) var<uniform> material: Params;
fn sample_surface() -> vec4<f32> { return tint(); }"#
            .into(),
    }
}

/// Bake `shader` beside the module it imports, which holds `tint`.
fn build(shader: &ProjectShaderSource, tint: &str) -> Result<ShaderLibrary, ShaderLibraryBuildError> {
    let helpers = ProjectShaderSource {
        surface: None,
        library_key: "helper".into(),
        virtual_path: "assets/shared/tint.wgsl".into(),
        source: tint.into(),
    };
    let sources = [shader.clone(), helpers];
    build_player_shader_library(&[], &sources, &[], &[ShaderBackend::Wgpu], None, &|| false).map(|built| built.0)
}

fn build_error(shader: &ProjectShaderSource) -> String {
    match build(shader, TINT) {
        Ok(_) => panic!("'{}' must not bake", shader.source),
        Err(error) => error.to_string(),
    }
}

#[test]
fn surface_failures_keep_provider_spans_and_import_invalidation() {
    let mut shader = source();
    let first = build(&shader, TINT).unwrap();
    let second = build(&shader, "fn tint() -> vec4<f32> { return vec4<f32>(1.0); }").unwrap();
    assert_eq!(first.len(), 2);
    assert_eq!(second.len(), 2);
    assert!(
        first
            .iter()
            .zip(second.iter())
            .all(|(old, new)| old.0 == new.0 && old.1 != new.1)
    );
    shader.source = shader.source.replace("return tint();", "return missing_function();");
    let error = build_error(&shader);
    assert!(error.contains("assets/surface.wgsl:"), "{error}");
    assert!(error.contains("missing_function"), "{error}");
}

#[test]
fn surface_providers_cannot_claim_engine_bindings_or_pass_entries() {
    let mut shader = source();
    shader
        .source
        .push_str("\n@group(1) @binding(37) var extra: texture_2d<f32>;\n");
    let error = build_error(&shader);
    assert!(error.contains("reserved binding"), "{error}");
    let mut shader = source();
    shader
        .source
        .push_str("\n@fragment fn extra() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }\n");
    let error = build_error(&shader);
    assert!(error.contains("cannot declare pass entry"), "{error}");
}

#[test]
fn conditional_surface_variants_cannot_change_the_material_layout() {
    let mut shader = source();
    shader.source = shader.source.replace(
        "struct Params {",
        "struct Params {\n#ifdef GPU_DRIVEN_INSTANCING\n_extra: vec4<f32>,\n#endif\n",
    );
    let error = build_error(&shader);
    assert!(error.contains("one group 3 material layout"), "{error}");
}

#[test]
fn surface_providers_cannot_override_engine_variant_flags() {
    let mut shader = source();
    shader.source.push_str("\n#define BINDLESS\n");
    let error = build_error(&shader);
    assert!(error.contains("cannot define engine variant flag"), "{error}");
}
