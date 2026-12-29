use std::collections::BTreeSet;

use acacia_shader::{ShaderVariantSet, validate_variant_set};

pub const LIGHT_RECORD_SIZE: u32 = 112;

/// `(member name, byte offset)` of `GpuLight3D`.
const LIGHT_MEMBERS: &[(&str, u32)] = &[
    ("position_range", 0),
    ("direction_type", 16),
    ("color_intensity", 32),
    ("spot_angles", 48),
    ("shape", 64),
    ("params", 80),
    ("extra", 96),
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

/// Asserts every `GpuLight3D` the named registries declare has the uploaded
/// layout, and returns the `crate/set` names that declare one.
pub fn light_declaring_sets(registries: &[(&'static str, &'static [ShaderVariantSet])]) -> BTreeSet<String> {
    let expected: Vec<(String, u32)> = LIGHT_MEMBERS
        .iter()
        .map(|(name, offset)| ((*name).to_string(), *offset))
        .collect();
    let mut declaring_sets = BTreeSet::new();

    for &(crate_name, sets) in registries {
        for set in sets {
            let variants = validate_variant_set(set).unwrap_or_else(|e| panic!("{e}"));
            for variant in variants {
                for (size, members) in light_struct_layouts(&variant.wgsl) {
                    let label = format!("{crate_name}/{} {:?}", variant.set_name, variant.defines);
                    assert_eq!(size, LIGHT_RECORD_SIZE, "{label}: GpuLight3D size");
                    assert_eq!(members, expected, "{label}: GpuLight3D members");
                    declaring_sets.insert(format!("{crate_name}/{}", variant.set_name));
                }
            }
        }
    }
    declaring_sets
}
