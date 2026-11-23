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

fn threadgroup_argument_count(source: &str, symbol: &str) -> usize {
    source
        .split_once(&format!("kernel void {symbol}("))
        .expect("emitted compute entry point")
        .1
        .split_once(") {")
        .expect("entry point signature")
        .0
        .lines()
        .filter(|line| {
            line.trim()
                .trim_start_matches(',')
                .trim_start()
                .starts_with("threadgroup ")
        })
        .count()
}

#[test]
fn threadgroup_arguments_keep_entry_order_and_alignment() {
    const WGSL: &str = r#"
@group(0) @binding(0) var<storage, read_write> output: array<u32>;
var<workgroup> unused: array<u32, 5>;
var<workgroup> compact: array<u32, 3>;
var<workgroup> wide: array<vec4<f32>, 2>;

@compute @workgroup_size(1)
fn compact_only() {
    compact[0] = 7u;
    workgroupBarrier();
    output[0] = compact[0];
}

fn shared_sum() -> u32 {
    return compact[0] + u32(wide[0].x);
}

@compute @workgroup_size(1)
fn both() {
    compact[0] = 3u;
    wide[0] = vec4<f32>(2.0);
    workgroupBarrier();
    output[0] = shared_sum();
}

@compute @workgroup_size(1)
fn no_scratch() {
    output[0] = 1u;
}
"#;
    let sets = [ShaderVariantSet {
        name: "metal_threadgroup_fixture",
        root_path: "metal_threadgroup_fixture.wgsl",
        root_source: WGSL,
        includes: &[],
        define_sets: &[&[]],
    }];
    let variant = acacia_shader::validate_variant_set(&sets[0])
        .unwrap()
        .remove(0);
    let variant = super::super::metadata::prepare_variant(variant).unwrap();
    let (source, abi) = emit_variant(&variant).unwrap();
    let source = String::from_utf8(source).unwrap();
    for entry in &abi.shader.entry_points {
        let expected = match entry.extension.logical_entry_point.as_str() {
            "compact_only" => vec![16],
            "both" => vec![16, 32],
            "no_scratch" => vec![],
            name => panic!("unexpected entry point {name}"),
        };
        assert_eq!(
            threadgroup_argument_count(&source, &entry.emitted_symbol),
            expected.len()
        );
        assert_eq!(entry.extension.threadgroup_memory_lengths, expected);
        assert_eq!(
            entry.extension.workgroup_memory_size,
            expected.iter().sum::<u32>()
        );
    }
    let encoded = encode_metal_backend_abi(&abi).unwrap();
    assert_eq!(
        acacia_rhi_metal::decode_metal_backend_abi(&encoded).unwrap(),
        abi
    );
}

#[cfg(feature = "acacia-water")]
#[test]
fn water_fft_abi_allocates_every_threadgroup_argument() {
    let variants = super::super::metadata::prepare_variants(&crate::player_shader_registries(&[
        "acacia-water",
    ]))
    .unwrap();
    let (source, abi) = emit_variant(&variants[0]).unwrap();
    let source = String::from_utf8(source).unwrap();
    for entry in &abi.shader.entry_points {
        let expected = match entry.extension.logical_entry_point.as_str() {
            "evolve" => vec![],
            "rows" | "columns" => vec![256 * 16; 2],
            name => panic!("unexpected water entry point {name}"),
        };
        assert_eq!(
            threadgroup_argument_count(&source, &entry.emitted_symbol),
            expected.len()
        );
        assert_eq!(entry.extension.threadgroup_memory_lengths, expected);
        assert_eq!(
            entry.extension.workgroup_memory_size,
            expected.iter().sum::<u32>()
        );
    }
}
