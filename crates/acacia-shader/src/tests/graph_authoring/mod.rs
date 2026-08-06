use super::*;

#[test]
fn stable_domain_descriptor() {
    let domain = shader_graph_domain();
    assert_eq!(domain.key.as_str(), SHADER_GRAPH_DOMAIN_KEY);
    assert_eq!(domain.id, domain.key.descriptor_id());
}
