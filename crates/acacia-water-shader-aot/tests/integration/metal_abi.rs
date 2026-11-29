use acacia_shader_aot::{package::metal::emit_variant, prepare_variant};
use acacia_shader_test_support::threadgroup_argument_count;
use acacia_water_shader_aot::VARIANT_SETS;

#[test]
fn water_fft_abi_allocates_every_threadgroup_argument() {
    let variant = acacia_shader::validate_variant_set(&VARIANT_SETS[0])
        .unwrap()
        .remove(0);
    let variant = prepare_variant(variant).unwrap();
    let (source, abi) = emit_variant(&variant).unwrap();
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
