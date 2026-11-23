use std::collections::BTreeSet;

use acacia_core::ShaderBackend;
use acacia_material::shader_registry::surface_shader_contract;
use acacia_material::surface_variants::SurfaceShaderKind;
use acacia_shader::VariantKey;
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};

fn source(kind: SurfaceShaderKind) -> ProjectShaderSource {
    let body = match kind {
        SurfaceShaderKind::Pbr => {
            r#"
fn sample_pbr_surface(input: VertexOutput) -> PbrSurface {
    return pbr_surface_base(
        tint(), normalize(input.world_normal), 0.0, 0.5, 1.0, vec3<f32>(0.0), 0.04, input.layer_mask,
    );
}
fn material_double_sided() -> bool { return material._acacia_double_sided != 0u; }
fn material_alpha_cutoff(input: VertexOutput) -> f32 { return material._acacia_alpha_cutoff; }
fn material_has_clearcoat() -> bool { return false; }
fn material_has_sheen() -> bool { return false; }
fn material_has_anisotropy() -> bool { return false; }
fn material_ior(input: VertexOutput) -> f32 { return 1.5; }
fn material_attenuation_color(input: VertexOutput) -> vec3<f32> { return vec3<f32>(1.0); }
fn material_attenuation_distance(input: VertexOutput) -> f32 { return 0.0; }
"#
        }
        SurfaceShaderKind::Unlit => {
            r#"
fn sample_unlit_surface(input: VertexOutput) -> vec4<f32> { return tint(); }
fn material_alpha_cutoff(input: VertexOutput) -> f32 { return material._acacia_alpha_cutoff; }
"#
        }
    };
    ProjectShaderSource {
        surface: Some(surface_shader_contract(kind)),
        library_key: format!("project://{kind:?}"),
        virtual_path: "assets/surface.wgsl".into(),
        source: format!(
            r#"#import "shared/tint.wgsl"
struct Params {{ _acacia_alpha_cutoff: f32, _acacia_double_sided: u32 }};
@group(3) @binding(0) var<uniform> material: Params;
{body}"#
        ),
    }
}

#[test]
fn surface_roots_bake_the_shared_variants_for_wgpu_and_vulkan() {
    for kind in [SurfaceShaderKind::Pbr, SurfaceShaderKind::Unlit] {
        let shader = source(kind);
        let tint = ProjectShaderSource {
            surface: None,
            library_key: "tint".into(),
            virtual_path: "assets/shared/tint.wgsl".into(),
            source: "fn tint() -> vec4<f32> { return vec4<f32>(0.2, 0.4, 0.6, 1.0); }".into(),
        };
        let backends = [ShaderBackend::Wgpu, ShaderBackend::Ash];
        let (library, built) =
            build_player_shader_library(&[], &[shader.clone(), tint], &[], &backends, None, &|| false).unwrap();
        let surface = built
            .iter()
            .find(|built| built.library_key == shader.library_key)
            .unwrap();
        let asset = surface.asset.as_ref().unwrap();
        assert!(acacia_shader::engine::shader_key(asset).defines.is_empty());
        assert_eq!(library.len(), kind.define_sets().len());
        for (key, package) in library.iter() {
            assert!(kind.supports(&key.defines, false));
            assert!(!key.defines.contains("BINDLESS"));
            assert_eq!(package.artifacts().len(), 2);
        }
        for defines in kind.define_sets() {
            let defines: BTreeSet<String> = defines.iter().map(|define| (*define).into()).collect();
            assert!(library.package(&VariantKey::new(&shader.library_key, defines)).is_ok());
        }
    }
}
