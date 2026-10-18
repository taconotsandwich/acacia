use super::*;
use acacia_shader::ShaderVariantSet;

/// Two runtime-sized arrays; each entry point reads only its own length.
const SOURCE: &str = r#"@group(0) @binding(0) var<storage, read_write> first: array<u32>;
@group(0) @binding(1) var<storage, read_write> second: array<u32>;

@compute @workgroup_size(1)
fn first_length() {
    first[0] = arrayLength(&first);
}

@compute @workgroup_size(1)
fn second_length() {
    second[0] = arrayLength(&second);
}
"#;
const SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "metal_sizes_fixture",
    root_path: "metal_sizes_fixture.wgsl",
    root_source: SOURCE,
    includes: &[],
    define_sets: &[&[]],
}];

/// The global behind each member of the translation unit's
/// `_mslBufferSizes` struct, in member order.
fn buffer_size_members(source: &str) -> Vec<usize> {
    let body = source
        .split("struct _mslBufferSizes {")
        .nth(1)
        .and_then(|rest| rest.split("};").next())
        .unwrap_or_else(|| panic!("the source declares no sizes struct:\n{source}"));
    body.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.strip_prefix("uint size")
                .and_then(|rest| rest.strip_suffix(';'))
                .and_then(|index| index.parse().ok())
                .unwrap_or_else(|| panic!("unexpected sizes struct member '{line}'"))
        })
        .collect()
}

#[test]
fn every_sized_entry_point_lays_out_the_whole_sizes_struct() {
    let variants = super::super::metadata::prepare_variants(&[("fixture", SETS)]).unwrap();
    let variant = &variants[0];
    let (source, abi) = emit_variant(variant).unwrap();
    let source = String::from_utf8(source).unwrap();
    let globals: Vec<_> = variant.module.global_variables.iter().collect();
    let expected: Vec<_> = buffer_size_members(&source)
        .into_iter()
        .map(|index| {
            let binding = globals[index].1.binding.expect("sized globals are bound");
            MetalSizedBinding {
                group: binding.group,
                binding: binding.binding,
            }
        })
        .collect();
    assert_eq!(expected.len(), 2, "both arrays are sized:\n{source}");
    assert_eq!(abi.shader.entry_points.len(), 2);
    for entry in &abi.shader.entry_points {
        assert_eq!(
            entry.extension.sized_bindings, expected,
            "entry point '{}' must fill every member of the sizes struct it reads",
            entry.extension.logical_entry_point
        );
    }
}
