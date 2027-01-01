use acacia_ecs::{Resource, World};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::settings::NavigationSettings;

use crate::{BakeError2D, NavMeshBakeSettings2D, NavMeshBuilder2D, NavigationSettings2D, NavigationWorld2D};

#[derive(PartialEq)]
struct SceneSnapshot {
    builder: NavMeshBuilder2D,
    agents: Vec<AgentType>,
    settings: NavMeshBakeSettings2D,
}

#[derive(Default)]
struct AutoBakeState(Option<SceneSnapshot>);

impl Resource for AutoBakeState {}

pub fn auto_bake_system(world: &mut World) {
    let config = world
        .get_resource::<NavigationSettings2D>()
        .map(|config| config.clone())
        .unwrap_or_default();
    if !config.auto_bake {
        return;
    }
    let mut agents = world
        .get_resource::<NavigationSettings>()
        .map(|config| config.agent_types.clone())
        .unwrap_or_default();
    if agents.is_empty() {
        agents.push(AgentType::default());
    }
    let snapshot = SceneSnapshot {
        builder: crate::collect::scene_builder(world),
        agents,
        settings: config.bake,
    };
    if world
        .get_resource::<AutoBakeState>()
        .is_some_and(|state| state.0.as_ref() == Some(&snapshot))
    {
        return;
    }
    let results: Vec<_> = snapshot
        .agents
        .iter()
        .map(|agent| (agent.id, snapshot.builder.bake(agent, &snapshot.settings)))
        .collect();
    if let Some(mut nav_world) = world.get_resource_mut::<NavigationWorld2D>() {
        let removed: Vec<_> = nav_world
            .auto_baked
            .iter()
            .copied()
            .filter(|id| !snapshot.agents.iter().any(|agent| agent.id == *id))
            .collect();
        for id in removed {
            nav_world.unload_nav_mesh(id);
        }
        for (id, result) in results {
            match result {
                Ok(mesh) => {
                    nav_world.load_nav_mesh(id, mesh);
                    nav_world.auto_baked.insert(id);
                }
                Err(BakeError2D::NoWalkableArea) => {
                    if nav_world.auto_baked.contains(&id) {
                        nav_world.unload_nav_mesh(id);
                    }
                }
                Err(error) => tracing::warn!("2D scene auto-bake failed for agent {}: {error}", id.value()),
            }
        }
    }
    world.insert_resource(AutoBakeState(Some(snapshot)));
}
