use acacia_app::Time;
use acacia_ecs::system::param::{EventWriter, Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep};
use acacia_navigation2d::{update_nav_mesh_agents_2d, AgentQuery2D};
use acacia_navigation3d::systems::{update_nav_mesh_agents_3d, AgentQuery3D};

use crate::{NavigationWorld, OffMeshLink, OffMeshLinkTraversal, RvoSimulation};

type AgentQueries<'w> = (AgentQuery3D<'w>, AgentQuery2D<'w>);

pub fn nav_mesh_agent_system(
    (agents_3d, agents_2d): AgentQueries<'_>,
    links: Query<&OffMeshLink, Active>,
    nav_world: Res<NavigationWorld>,
    mut rvo: ResMut<RvoSimulation>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
    mut events: EventWriter<OffMeshLinkTraversal>,
) {
    let dt = fixed_timestep
        .as_ref()
        .map(|timestep| timestep.fixed_delta_secs)
        .filter(|delta| *delta > 0.0)
        .unwrap_or_else(|| time.delta_secs())
        .max(0.0);

    update_nav_mesh_agents_3d(agents_3d, links, &nav_world, &mut rvo, dt, &mut events);
    update_nav_mesh_agents_2d(agents_2d, &*nav_world, &mut rvo, dt);
}
