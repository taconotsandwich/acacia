//! Revision-driven asynchronous 3D scene auto-baking.

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{Active, ChangeCursor, ChangeRead, ChangeReader, Component, Resource, With, World, WorldTransform3D};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::settings::NavigationSettings;

use crate::bake::{
    BakeError3D, BakeHandle, NavMeshBakeSettings3D, NavMeshBuilder3D, owning_surface_entity, scene_builder,
};
use crate::components::{NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSurface3D};
use crate::off_mesh_link::OffMeshLink;
use crate::resources::NavigationWorld3D;
use crate::settings::{NavigationBakeDefaults, NavigationSettings3D};
use crate::source::NavMeshSource3D;

const KIND_SURFACE: u8 = 1 << 0;
const KIND_SOURCE: u8 = 1 << 1;
const KIND_STATIC_OBSTACLE: u8 = 1 << 2;
const KIND_OFF_MESH_LINK: u8 = 1 << 3;
const KIND_AREA_MODIFIER: u8 = 1 << 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ActiveNavRow {
    entity: Entity,
    kinds: u8,
    has_transform: bool,
    owning_surface: Option<Entity>,
}

struct InFlightBake3D {
    discard: bool,
    handles: Vec<(NavAgentTypeId, u32, BakeHandle)>,
}

pub(crate) struct AutoBakeState3D {
    initialized: bool,
    cursor: ChangeCursor,
    last_rows: Vec<ActiveNavRow>,
    last_agents: Vec<AgentType>,
    last_bake: NavigationBakeDefaults,
    pending_dirty: bool,
    in_flight: Option<InFlightBake3D>,
    #[cfg(test)]
    scene_builds: u64,
}

impl Default for AutoBakeState3D {
    fn default() -> Self {
        Self {
            initialized: false,
            cursor: ChangeCursor::START,
            last_rows: Vec::new(),
            last_agents: Vec::new(),
            last_bake: NavigationBakeDefaults::default(),
            pending_dirty: false,
            in_flight: None,
            #[cfg(test)]
            scene_builds: 0,
        }
    }
}

impl Resource for AutoBakeState3D {}

pub(crate) fn auto_bake_is_pending(world: &World) -> bool {
    let enabled = world
        .get_resource::<NavigationSettings3D>()
        .is_none_or(|config| config.auto_bake);
    world
        .get_resource::<AutoBakeState3D>()
        .is_some_and(|state| state.in_flight.is_some() || (enabled && state.pending_dirty))
}

pub fn auto_bake_system_3d(world: &mut World) {
    let config = world
        .get_resource::<NavigationSettings3D>()
        .map(|config| config.clone())
        .unwrap_or_default();
    if !config.auto_bake {
        let has_in_flight = world
            .get_resource::<AutoBakeState3D>()
            .is_some_and(|state| state.in_flight.is_some());
        if has_in_flight && let Some(mut state) = world.get_resource_mut::<AutoBakeState3D>() {
            let state = &mut *state;
            if let Some(in_flight) = state.in_flight.as_mut() {
                if in_flight.handles.iter().all(|(_, _, handle)| handle.is_complete()) {
                    state.in_flight = None;
                } else {
                    in_flight.discard = true;
                }
            }
            state.pending_dirty = true;
        }
        return;
    }

    let mut agents = world
        .get_resource::<NavigationSettings>()
        .map(|settings| settings.agent_types.clone())
        .unwrap_or_default();
    if agents.is_empty() {
        agents.push(AgentType::default());
    }

    let rows = collect_active_nav_rows(world);
    let current_cursor = world.change_cursor();
    let changed = match world.get_resource::<AutoBakeState3D>() {
        None => true,
        Some(state) => scene_changed_since(world, &state, &rows, &agents, &config.bake),
    };
    let has_work = changed
        || world
            .get_resource::<AutoBakeState3D>()
            .is_some_and(|state| state.in_flight.is_some() || state.pending_dirty);
    if !has_work {
        return;
    }

    if world.get_resource::<AutoBakeState3D>().is_none() {
        world.insert_resource(AutoBakeState3D::default());
    }

    let (ready_batch, should_launch, bake_settings) = {
        let mut state = world.resource_mut::<AutoBakeState3D>();
        let state = &mut *state;
        if changed {
            state.initialized = true;
            state.cursor = current_cursor;
            state.last_rows = rows;
            state.last_agents = agents.clone();
            state.last_bake = config.bake.clone();
            state.pending_dirty = true;
        }

        let mut ready_batch = None;
        if let Some(in_flight) = state.in_flight.as_ref()
            && in_flight.handles.iter().all(|(_, _, handle)| handle.is_complete())
        {
            ready_batch = state.in_flight.take();
        }

        let should_launch = state.in_flight.is_none() && state.pending_dirty;
        if should_launch {
            state.pending_dirty = false;
        }
        (ready_batch, should_launch, config.bake.to_bake_settings())
    };

    if let Some(finished) = ready_batch
        && !finished.discard
    {
        apply_finished_bake(world, &agents, finished);
    }

    if should_launch {
        let builder = scene_builder(world);
        let handles = start_async_bakes(world, &builder, &agents, &bake_settings);
        let mut state = world.resource_mut::<AutoBakeState3D>();
        let state = &mut *state;
        #[cfg(test)]
        {
            state.scene_builds = state.scene_builds.saturating_add(1);
        }
        state.in_flight = Some(InFlightBake3D {
            discard: false,
            handles,
        });
    }
}

fn start_async_bakes(
    world: &World,
    builder: &NavMeshBuilder3D,
    agents: &[AgentType],
    settings: &NavMeshBakeSettings3D,
) -> Vec<(NavAgentTypeId, u32, BakeHandle)> {
    let nav_world = world.get_resource::<NavigationWorld3D>();
    agents
        .iter()
        .map(|agent| {
            let start_gen = nav_world.as_deref().map_or(0, |nav| nav.base_mesh_generation(agent.id));
            (agent.id, start_gen, builder.bake_async(agent, settings))
        })
        .collect()
}

fn apply_finished_bake(world: &mut World, current_agents: &[AgentType], mut batch: InFlightBake3D) {
    let results: Vec<_> = batch
        .handles
        .iter_mut()
        .filter_map(|(id, start_gen, handle)| handle.try_take().map(|result| (*id, *start_gen, result)))
        .collect();
    let Some(mut nav_world) = world.get_resource_mut::<NavigationWorld3D>() else {
        return;
    };
    nav_world.set_agent_types(current_agents.to_vec());
    let removed: Vec<_> = nav_world
        .auto_baked
        .iter()
        .copied()
        .filter(|id| !current_agents.iter().any(|agent| agent.id == *id))
        .collect();
    for id in removed {
        nav_world.unload_nav_mesh(id);
    }
    for (id, start_gen, result) in results {
        if !current_agents.iter().any(|agent| agent.id == id) {
            continue;
        }
        if nav_world.base_mesh_generation(id) != start_gen {
            continue;
        }
        match result {
            Ok(mesh) => {
                nav_world.load_nav_mesh(id, mesh);
                nav_world.auto_baked.insert(id);
            }
            Err(BakeError3D::NoGeometry) => {
                if nav_world.auto_baked.contains(&id) {
                    nav_world.unload_nav_mesh(id);
                }
            }
            Err(error) => tracing::warn!("3D scene auto-bake failed for agent {}: {error}", id.0),
        }
    }
}

fn scene_changed_since(
    world: &World,
    state: &AutoBakeState3D,
    rows: &[ActiveNavRow],
    agents: &[AgentType],
    bake: &NavigationBakeDefaults,
) -> bool {
    if !state.initialized || agents != state.last_agents || bake != &state.last_bake || rows != state.last_rows {
        return true;
    }
    let read = world.change_read(&ChangeReader::from_cursor(state.cursor));
    if read.after() == read.through() {
        return false;
    }
    rows.iter().any(|row| row_modified_in_window(world, *row, read))
}

fn row_modified_in_window(world: &World, row: ActiveNavRow, read: ChangeRead) -> bool {
    if (row.kinds & KIND_SURFACE) != 0 && component_written::<NavMeshSurface3D>(world, row.entity, read) {
        return true;
    }
    if (row.kinds & KIND_SOURCE) != 0 {
        if component_written::<NavMeshSource3D>(world, row.entity, read) {
            return true;
        }
        if row.has_transform && component_written::<WorldTransform3D>(world, row.entity, read) {
            return true;
        }
        if let Some(owner) = row.owning_surface
            && component_written::<NavMeshSurface3D>(world, owner, read)
        {
            return true;
        }
    }
    if (row.kinds & KIND_STATIC_OBSTACLE) != 0 {
        if component_written::<NavMeshObstacle3D>(world, row.entity, read) {
            return true;
        }
        if row.has_transform && component_written::<WorldTransform3D>(world, row.entity, read) {
            return true;
        }
    }
    if (row.kinds & KIND_OFF_MESH_LINK) != 0 && component_written::<OffMeshLink>(world, row.entity, read) {
        return true;
    }
    if (row.kinds & KIND_AREA_MODIFIER) != 0 {
        if component_written::<NavMeshAreaModifier>(world, row.entity, read) {
            return true;
        }
        if row.has_transform && component_written::<WorldTransform3D>(world, row.entity, read) {
            return true;
        }
    }
    false
}

fn component_written<C: Component>(world: &World, entity: Entity, read: ChangeRead) -> bool {
    world
        .component_change_by_id(entity, ComponentTypeId::of::<C>(), read)
        .is_some_and(|change| change.added || change.changed)
}

fn collect_active_nav_rows(world: &World) -> Vec<ActiveNavRow> {
    let mut pairs: Vec<(Entity, u8)> = Vec::new();
    world.query_each::<Entity, Active, With<NavMeshSurface3D>>(|entity| pairs.push((entity, KIND_SURFACE)));
    world.query_each::<Entity, Active, With<NavMeshSource3D>>(|entity| pairs.push((entity, KIND_SOURCE)));
    world.query_each::<(Entity, &NavMeshObstacle3D), Active, ()>(|(entity, obstacle)| {
        if !obstacle.carve {
            pairs.push((entity, KIND_STATIC_OBSTACLE));
        }
    });
    world.query_each::<Entity, Active, With<OffMeshLink>>(|entity| pairs.push((entity, KIND_OFF_MESH_LINK)));
    world.query_each::<Entity, Active, With<NavMeshAreaModifier>>(|entity| pairs.push((entity, KIND_AREA_MODIFIER)));
    pairs.sort_unstable_by_key(|(entity, _)| *entity);

    let mut rows: Vec<ActiveNavRow> = Vec::with_capacity(pairs.len());
    for (entity, kind) in pairs {
        if let Some(last) = rows.last_mut()
            && last.entity == entity
        {
            last.kinds |= kind;
            if (kind & KIND_SOURCE) != 0 && last.owning_surface.is_none() {
                last.owning_surface = owning_surface_entity(world, entity);
            }
            continue;
        }
        rows.push(ActiveNavRow {
            entity,
            kinds: kind,
            has_transform: world.get_component::<WorldTransform3D>(entity).is_some(),
            owning_surface: ((kind & KIND_SOURCE) != 0)
                .then(|| owning_surface_entity(world, entity))
                .flatten(),
        });
    }
    rows
}

#[cfg(test)]
#[path = "../tests/systems/auto_bake.rs"]
mod tests;
