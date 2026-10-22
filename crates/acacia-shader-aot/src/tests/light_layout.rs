//! Every engine shader that declares the 3D light record reads the layout
//! `acacia_material::prepare_lights` uploads.

use super::*;

/// `(member name, byte offset)` of `GpuLight3D` v2.
const LIGHT_MEMBERS: &[(&str, u32)] = &[
    ("position_range", 0),
    ("direction_type", 16),
    ("color_intensity", 32),
    ("spot_angles", 48),
    ("shape", 64),
    ("params", 80),
];

fn light_struct_layouts(wgsl: &str) -> Vec<(u32, Vec<(String, u32)>)> {
    let module = naga::front::wgsl::parse_str(wgsl).expect("validated variant parses");
    let mut layouter = naga::proc::Layouter::default();
    layouter.update(module.to_ctx()).unwrap();
    module
        .types
        .iter()
        .filter(|(_, ty)| ty.name.as_deref() == Some("GpuLight3D"))
        .map(|(handle, ty)| {
            let naga::TypeInner::Struct { members, .. } = &ty.inner else {
                panic!("GpuLight3D must be a struct");
            };
            let members = members
                .iter()
                .map(|member| (member.name.clone().unwrap_or_default(), member.offset))
                .collect();
            (layouter[handle].size, members)
        })
        .collect()
}

#[test]
fn engine_light_structs_match_the_uploaded_light_layout() {
    let runtime_size = std::mem::size_of::<acacia_material::GpuLight3D>() as u32;
    let expected: Vec<(String, u32)> = LIGHT_MEMBERS
        .iter()
        .map(|(name, offset)| ((*name).to_string(), *offset))
        .collect();
    let mut declaring_sets = BTreeSet::new();

    for (crate_name, sets) in ENGINE_SHADER_REGISTRIES {
        for set in *sets {
            let variants = validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
            for variant in variants {
                for (size, members) in light_struct_layouts(&variant.wgsl) {
                    let label = format!("{crate_name}/{} {:?}", variant.set_name, variant.defines);
                    assert_eq!(size, runtime_size, "{label}: GpuLight3D size");
                    assert_eq!(members, expected, "{label}: GpuLight3D members");
                    declaring_sets.insert(format!("{crate_name}/{}", variant.set_name));
                }
            }
        }
    }

    for set in [
        "acacia-material/lit_forward",
        "acacia-material/pbr_gbuffer",
        "acacia-material/pbr_deferred_lighting",
        "acacia-material/forward_plus_cluster",
        "acacia-material/stylized_forward",
        "acacia-post/volumetric_scatter",
    ] {
        assert!(
            declaring_sets.contains(set),
            "{set} declares GpuLight3D; found {declaring_sets:?}"
        );
    }
}
