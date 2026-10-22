#[test]
fn painter_shader_variants_validate() {
    for set in acacia_terrain::terrain2d::SHAPE_SHADER_VARIANTS {
        acacia_shader::validate_variant_set(set).expect("valid Terrain2D painter variants");
    }
}
