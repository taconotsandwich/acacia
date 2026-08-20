use super::*;

#[test]
fn stable_domain_descriptor() {
    let domain = shader_graph_domain();
    assert_eq!(domain.key.as_str(), SHADER_GRAPH_DOMAIN_KEY);
    assert_eq!(domain.id, domain.key.descriptor_id());
}

#[test]
fn identifier_sanitization_matches_layout_rules() {
    let mut used = HashSet::new();
    assert_eq!(unique_wgsl_name("2-D Tint", &mut used), "_2_D_Tint");
    assert_eq!(unique_wgsl_name("2 D Tint", &mut used), "_2_D_Tint_1");
}
