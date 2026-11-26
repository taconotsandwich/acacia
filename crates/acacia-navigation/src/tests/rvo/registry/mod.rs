use super::*;
use crate::rvo::RvoAgentParams;

struct AgentA;
struct AgentB;

#[test]
fn releasing_undriven_agents_leaves_driven_and_foreign_agents() {
    let mut rvo = RvoSimulation::new();
    let mut registry_a = RvoAgentRegistry::<AgentA>::default();
    let mut registry_b = RvoAgentRegistry::<AgentB>::default();
    let kept = Entity::new(1, 1);
    let dropped = Entity::new(2, 1);
    let foreign = Entity::new(3, 1);
    for entity in [kept, dropped, foreign] {
        rvo.add_agent(entity, RvoAgentParams::default());
    }

    registry_a.drive(kept);
    registry_a.drive(dropped);
    registry_a.release_undriven(&mut rvo);
    registry_b.drive(foreign);
    registry_b.release_undriven(&mut rvo);
    assert_eq!(rvo.agent_count(), 3);

    registry_a.drive(kept);
    registry_a.release_undriven(&mut rvo);
    assert!(rvo.get_velocity(kept).is_some());
    assert!(rvo.get_velocity(dropped).is_none());
    assert!(
        rvo.get_velocity(foreign).is_some(),
        "one registry must not release another registry's agents"
    );
}
