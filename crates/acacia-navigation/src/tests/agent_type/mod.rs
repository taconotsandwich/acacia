use super::*;

#[test]
fn default_agent_type_matches_spec() {
    let agent = AgentType::default();
    assert_eq!(agent.id, NavAgentTypeId::new(0));
    assert_eq!(agent.name, "Humanoid");
    assert!((agent.radius - 0.5).abs() < f32::EPSILON);
    assert!((agent.height - 2.0).abs() < f32::EPSILON);
    assert!((agent.step_height - 0.4).abs() < f32::EPSILON);
    assert!((agent.max_slope - 0.785).abs() < f32::EPSILON);
}
