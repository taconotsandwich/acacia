#[test]
#[ignore = "invokes the Apple Metal toolchain for the complete engine corpus"]
#[cfg(target_os = "macos")]
fn engine_metal_library_covers_the_validated_corpus() {
    let registry = crate::package_shaders::registry();
    let report = acacia_shader_aot::validate_registries(&registry.registries).unwrap();
    let library = acacia_shader_aot::build_shader_library(
        &registry.registries,
        &[acacia_shader_aot::ShaderBackend::Metal],
    )
    .unwrap();
    assert_eq!(library.len(), report.total_variants);
    assert!(
        library
            .iter()
            .all(|(_, package)| package.artifact(acacia_rhi::BackendId::METAL).is_some())
    );
    let encoded = library.encode().unwrap();
    assert_eq!(
        acacia_shader::ShaderLibrary::decode(&encoded)
            .unwrap()
            .len(),
        library.len()
    );
}
