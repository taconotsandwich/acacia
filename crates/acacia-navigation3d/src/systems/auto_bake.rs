//! Revision-driven asynchronous 3D scene auto-baking.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{
    Active, Added, ChangeRead, ChangeReader, Changed, Component, Deactivated, IncludeInactive, Parent, Resource, With,
    World, WorldTransform3D,
};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::settings::NavigationSettings;

use crate::bake::{BakeError3D, BakeHandle, NavMeshBakeSettings3D, NavMeshBuilder3D, scene_builder};
use crate::components::{NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSurface3D};
use crate::off_mesh_link::OffMeshLink;
use crate::resources::NavigationWorld3D;
use crate::settings::{NavigationBakeDefaults, NavigationSettings3D};
use crate::source::NavMeshSource3D;

/// Number of quiet fixed ticks a moving source, static obstacle, or area
/// modifier must rest without a transform write before triggering a rebake.
const MOVING_REST_TICKS: u32 = 30;

#[derive(Default)]
struct AutoBakeRemovals3D {
    immediate: bool,
    obstacles: Vec<Entity>,
    reparented: Vec<Entity>,
    removed_transforms: Vec<Entity>,
}

impl Resource for AutoBakeRemovals3D {}

struct InFlightBake3D {
    discard: bool,
    handles: Vec<(NavAgentTypeId, u32, BakeHandle)>,
}

#[derive(Default)]
pub(crate) struct AutoBakeState3D {
    initialized: bool,
    hooks_installed: bool,
    reader: ChangeReader,
    active_static_obstacles: BTreeSet<Entity>,
    moving_quiet_ticks: BTreeMap<Entity, u32>,
    last_agents: Vec<AgentType>,
    last_bake: NavigationBakeDefaults,
    pending_dirty: bool,
    in_flight: Option<InFlightBake3D>,
    #[cfg(test)]
    scene_builds: u64,
    #[cfg(test)]
    evaluated_entities: u64,
}

impl Resource for AutoBakeState3D {}

pub(crate) fn auto_bake_is_pending(world: &World) -> bool {
    let enabled = world
        .get_resource::<NavigationSettings3D>()
        .is_none_or(|config| config.auto_bake);
    world.get_resource::<AutoBakeState3D>().is_some_and(|state| {
        state.in_flight.is_some() || (enabled && (state.pending_dirty || !state.moving_quiet_ticks.is_empty()))
    })
}

pub fn auto_bake_system_3d(world: &mut World) {
    let config = world
        .get_resource::<NavigationSettings3D>()
        .map(|config| config.clone())
        .unwrap_or_default();
    if !config.auto_bake {
        pause_auto_bake(world);
        return;
    }

    let mut agents = world
        .get_resource::<NavigationSettings>()
        .map(|settings| settings.agent_types.clone())
        .unwrap_or_default();
    if agents.is_empty() {
        agents.push(AgentType::default());
    }

    ensure_auto_bake_installed(world);
    let changed = poll_scene_changes(world, &agents, &config.bake);

    let (ready_batch, should_launch, bake_settings) = {
        let mut state = world.resource_mut::<AutoBakeState3D>();
        let state = &mut *state;
        if changed {
            state.pending_dirty = true;
        }
        if state.in_flight.is_none() && !state.pending_dirty {
            return;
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
            state.moving_quiet_ticks.clear();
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

fn pause_auto_bake(world: &mut World) {
    if let Some(mut removals) = world.get_resource_mut::<AutoBakeRemovals3D>() {
        *removals = AutoBakeRemovals3D::default();
    }
    let Some(mut state) = world.get_resource_mut::<AutoBakeState3D>() else {
        return;
    };
    let state = &mut *state;
    if state.initialized || state.in_flight.is_some() {
        state.initialized = false;
        state.active_static_obstacles.clear();
        state.moving_quiet_ticks.clear();
        state.pending_dirty = true;
    }
    if let Some(in_flight) = state.in_flight.as_mut() {
        if in_flight.handles.iter().all(|(_, _, handle)| handle.is_complete()) {
            state.in_flight = None;
        } else {
            in_flight.discard = true;
        }
    }
}

fn ensure_auto_bake_installed(world: &mut World) {
    if world.get_resource::<AutoBakeRemovals3D>().is_none() {
        world.insert_resource(AutoBakeRemovals3D::default());
    }
    if world.get_resource::<AutoBakeState3D>().is_none() {
        world.insert_resource(AutoBakeState3D::default());
    }
    if world.resource::<AutoBakeState3D>().hooks_installed {
        return;
    }
    for type_id in [
        ComponentTypeId::of::<NavMeshSurface3D>(),
        ComponentTypeId::of::<NavMeshSource3D>(),
        ComponentTypeId::of::<OffMeshLink>(),
        ComponentTypeId::of::<NavMeshAreaModifier>(),
    ] {
        world.on_remove(
            type_id,
            ComponentHook {
                label: "nav3d_auto_bake_immediate_removal",
                callback: Arc::new(|world, _| {
                    if let Some(mut removals) = world.get_resource_mut::<AutoBakeRemovals3D>() {
                        removals.immediate = true;
                    }
                }),
            },
        );
    }
    world.on_remove(
        ComponentTypeId::of::<NavMeshObstacle3D>(),
        ComponentHook {
            label: "nav3d_auto_bake_obstacle_removal",
            callback: Arc::new(|world, entity| {
                if let Some(mut removals) = world.get_resource_mut::<AutoBakeRemovals3D>() {
                    removals.obstacles.push(entity);
                }
            }),
        },
    );
    world.on_remove(
        ComponentTypeId::of::<Parent>(),
        ComponentHook {
            label: "nav3d_auto_bake_parent_removal",
            callback: Arc::new(|world, entity| {
                if let Some(mut removals) = world.get_resource_mut::<AutoBakeRemovals3D>() {
                    removals.reparented.push(entity);
                }
            }),
        },
    );
    world.on_remove(
        ComponentTypeId::of::<WorldTransform3D>(),
        ComponentHook {
            label: "nav3d_auto_bake_transform_removal",
            callback: Arc::new(|world, entity| {
                if let Some(mut removals) = world.get_resource_mut::<AutoBakeRemovals3D>() {
                    removals.removed_transforms.push(entity);
                }
            }),
        },
    );
    world.resource_mut::<AutoBakeState3D>().hooks_installed = true;
}

fn poll_scene_changes(world: &mut World, agents: &[AgentType], bake: &NavigationBakeDefaults) -> bool {
    let initialized = world.resource::<AutoBakeState3D>().initialized;
    if !initialized {
        let mut static_obstacles = BTreeSet::new();
        world.query_each::<(Entity, &NavMeshObstacle3D), Active, ()>(|(entity, obstacle)| {
            if !obstacle.carve {
                static_obstacles.insert(entity);
            }
        });
        *world.resource_mut::<AutoBakeRemovals3D>() = AutoBakeRemovals3D::default();
        let cursor = world.change_cursor();
        let mut state = world.resource_mut::<AutoBakeState3D>();
        state.initialized = true;
        state.reader.advance_to(cursor);
        state.active_static_obstacles = static_obstacles;
        state.moving_quiet_ticks.clear();
        state.last_agents = agents.to_vec();
        state.last_bake = bake.clone();
        return true;
    }

    let removals = std::mem::take(&mut *world.resource_mut::<AutoBakeRemovals3D>());
    let (reader, mut static_obstacles, mut moving_quiet_ticks, config_changed) = {
        let mut state = world.resource_mut::<AutoBakeState3D>();
        let config_changed = agents != state.last_agents || bake != &state.last_bake;
        (
            state.reader,
            std::mem::take(&mut state.active_static_obstacles),
            std::mem::take(&mut state.moving_quiet_ticks),
            config_changed,
        )
    };

    let read = world.change_read(&reader);
    if !config_changed && !removals.any() && moving_quiet_ticks.is_empty() && read.after() == read.through() {
        let mut state = world.resource_mut::<AutoBakeState3D>();
        state.active_static_obstacles = static_obstacles;
        return false;
    }

    #[cfg(test)]
    let mut evaluated = 0u64;
    #[cfg(not(test))]
    let mut evaluated = ();

    let mut immediate = config_changed || removals.immediate || direct_bake_inputs_changed(world, reader, read);
    if reconcile_static_obstacles(
        world,
        reader,
        read,
        &removals.obstacles,
        &mut static_obstacles,
        &mut evaluated,
    ) {
        immediate = true;
    }
    if !immediate && hierarchy_or_transform_removals_dirty(world, read, &removals, &static_obstacles, &mut evaluated) {
        immediate = true;
    }

    let rested = update_moving_rest_ticks(
        world,
        reader,
        read,
        &static_obstacles,
        &mut moving_quiet_ticks,
        &mut evaluated,
    );

    let mut state = world.resource_mut::<AutoBakeState3D>();
    state.reader.advance_to(read.through());
    state.active_static_obstacles = static_obstacles;
    state.moving_quiet_ticks = moving_quiet_ticks;
    if config_changed {
        state.last_agents = agents.to_vec();
        state.last_bake = bake.clone();
    }
    #[cfg(test)]
    {
        state.evaluated_entities = state.evaluated_entities.saturating_add(evaluated);
    }
    immediate || rested
}

impl AutoBakeRemovals3D {
    fn any(&self) -> bool {
        self.immediate
            || !self.obstacles.is_empty()
            || !self.reparented.is_empty()
            || !self.removed_transforms.is_empty()
    }
}

#[cfg(test)]
type EvalCounter = u64;
#[cfg(not(test))]
type EvalCounter = ();

#[inline]
fn bump_eval(_counter: &mut EvalCounter) {
    #[cfg(test)]
    {
        *_counter = _counter.saturating_add(1);
    }
}

fn direct_bake_inputs_changed(world: &World, reader: ChangeReader, read: ChangeRead) -> bool {
    if read.after() == read.through() {
        return false;
    }
    for type_id in [
        ComponentTypeId::of::<NavMeshSurface3D>(),
        ComponentTypeId::of::<NavMeshSource3D>(),
        ComponentTypeId::of::<OffMeshLink>(),
        ComponentTypeId::of::<NavMeshAreaModifier>(),
    ] {
        if world.iter_component_changes_by_id(type_id, read).next().is_some() {
            return true;
        }
    }
    has_component_flip::<NavMeshSurface3D>(world, reader)
        || has_component_flip::<NavMeshSource3D>(world, reader)
        || has_component_flip::<OffMeshLink>(world, reader)
        || has_component_flip::<NavMeshAreaModifier>(world, reader)
}

fn reconcile_static_obstacles(
    world: &World,
    reader: ChangeReader,
    read: ChangeRead,
    removed: &[Entity],
    static_obstacles: &mut BTreeSet<Entity>,
    evaluated: &mut EvalCounter,
) -> bool {
    let mut dirty = false;
    for &entity in removed {
        bump_eval(evaluated);
        if static_obstacles.remove(&entity) {
            dirty = true;
        }
    }
    if read.after() == read.through() {
        return dirty;
    }

    let mut candidates = Vec::new();
    let mut probe = reader;
    world.query_each_tracked::<Entity, IncludeInactive, Deactivated<NavMeshObstacle3D>>(&mut probe, |(_, entity)| {
        candidates.push(entity);
    });
    let mut probe = reader;
    world.query_each_tracked::<Entity, Active, Added<NavMeshObstacle3D>>(&mut probe, |entity| {
        candidates.push(entity);
    });
    candidates.extend(
        world
            .iter_component_changes_by_id(ComponentTypeId::of::<NavMeshObstacle3D>(), read)
            .map(|change| change.entity),
    );
    candidates.sort_unstable();
    candidates.dedup();

    for entity in candidates {
        bump_eval(evaluated);
        let now_static = world
            .query_one::<&NavMeshObstacle3D, Active, ()>(entity)
            .is_some_and(|query| !query.get().carve);
        if now_static {
            static_obstacles.insert(entity);
            dirty = true;
        } else if static_obstacles.remove(&entity) {
            dirty = true;
        }
    }
    dirty
}

fn hierarchy_or_transform_removals_dirty(
    world: &World,
    read: ChangeRead,
    removals: &AutoBakeRemovals3D,
    static_obstacles: &BTreeSet<Entity>,
    evaluated: &mut EvalCounter,
) -> bool {
    for &entity in &removals.removed_transforms {
        bump_eval(evaluated);
        if is_active_bake_transformed(world, entity, static_obstacles) {
            return true;
        }
    }

    let mut reparented = removals.reparented.clone();
    if read.after() != read.through() {
        reparented.extend(
            world
                .iter_component_changes_by_id(ComponentTypeId::of::<Parent>(), read)
                .map(|change| change.entity),
        );
    }
    if reparented.is_empty() {
        return false;
    }
    reparented.sort_unstable();
    reparented.dedup();
    for entity in reparented {
        bump_eval(evaluated);
        if subtree_has_active_source(world, entity) {
            return true;
        }
    }
    false
}

fn subtree_has_active_source(world: &World, root: Entity) -> bool {
    if !world.is_alive(root) {
        return false;
    }
    if world.query_one::<&NavMeshSource3D, Active, ()>(root).is_some() {
        return true;
    }
    world
        .collect_descendants(root)
        .into_iter()
        .any(|node| world.query_one::<&NavMeshSource3D, Active, ()>(node).is_some())
}

fn update_moving_rest_ticks(
    world: &World,
    reader: ChangeReader,
    read: ChangeRead,
    static_obstacles: &BTreeSet<Entity>,
    moving_quiet_ticks: &mut BTreeMap<Entity, u32>,
    evaluated: &mut EvalCounter,
) -> bool {
    let mut rested = false;
    if !moving_quiet_ticks.is_empty() {
        let tracked: Vec<Entity> = moving_quiet_ticks.keys().copied().collect();
        for entity in tracked {
            bump_eval(evaluated);
            if !is_active_bake_transformed(world, entity, static_obstacles) {
                moving_quiet_ticks.remove(&entity);
                continue;
            }
            if component_written::<WorldTransform3D>(world, entity, read) {
                moving_quiet_ticks.insert(entity, 0);
            } else if let Some(quiet) = moving_quiet_ticks.get_mut(&entity) {
                *quiet += 1;
                if *quiet >= MOVING_REST_TICKS {
                    moving_quiet_ticks.remove(&entity);
                    rested = true;
                }
            }
        }
    }

    if read.after() != read.through() {
        collect_transform_movers::<NavMeshSource3D>(world, reader, moving_quiet_ticks, evaluated);
        collect_transform_movers::<NavMeshAreaModifier>(world, reader, moving_quiet_ticks, evaluated);
        if !static_obstacles.is_empty() {
            collect_static_obstacle_movers(world, reader, static_obstacles, moving_quiet_ticks, evaluated);
        }
    }
    rested
}

fn record_mover(moving_quiet_ticks: &mut BTreeMap<Entity, u32>, entity: Entity, evaluated: &mut EvalCounter) {
    if let std::collections::btree_map::Entry::Vacant(slot) = moving_quiet_ticks.entry(entity) {
        bump_eval(evaluated);
        slot.insert(0);
    }
}

fn collect_transform_movers<C: Component + 'static>(
    world: &World,
    reader: ChangeReader,
    moving_quiet_ticks: &mut BTreeMap<Entity, u32>,
    evaluated: &mut EvalCounter,
) {
    let mut probe = reader;
    world.query_each_tracked::<Entity, Active, (Changed<WorldTransform3D>, With<C>)>(&mut probe, |entity| {
        record_mover(moving_quiet_ticks, entity, evaluated);
    });
    let mut probe = reader;
    world.query_each_tracked::<Entity, Active, (Added<WorldTransform3D>, With<C>)>(&mut probe, |entity| {
        record_mover(moving_quiet_ticks, entity, evaluated);
    });
}

fn collect_static_obstacle_movers(
    world: &World,
    reader: ChangeReader,
    static_obstacles: &BTreeSet<Entity>,
    moving_quiet_ticks: &mut BTreeMap<Entity, u32>,
    evaluated: &mut EvalCounter,
) {
    let mut probe = reader;
    world.query_each_tracked::<Entity, Active, (Changed<WorldTransform3D>, With<NavMeshObstacle3D>)>(
        &mut probe,
        |entity| {
            if static_obstacles.contains(&entity) {
                record_mover(moving_quiet_ticks, entity, evaluated);
            }
        },
    );
    let mut probe = reader;
    world.query_each_tracked::<Entity, Active, (Added<WorldTransform3D>, With<NavMeshObstacle3D>)>(
        &mut probe,
        |entity| {
            if static_obstacles.contains(&entity) {
                record_mover(moving_quiet_ticks, entity, evaluated);
            }
        },
    );
}

fn is_active_bake_transformed(world: &World, entity: Entity, static_obstacles: &BTreeSet<Entity>) -> bool {
    world.query_one::<&NavMeshSource3D, Active, ()>(entity).is_some()
        || static_obstacles.contains(&entity)
        || world.query_one::<&NavMeshAreaModifier, Active, ()>(entity).is_some()
}

fn has_component_flip<C: Component + 'static>(world: &World, reader: ChangeReader) -> bool {
    let mut flipped = false;
    let mut probe = reader;
    world.query_each_tracked::<Entity, IncludeInactive, Deactivated<C>>(&mut probe, |_| flipped = true);
    if flipped {
        return true;
    }
    let mut probe = reader;
    world.query_each_tracked::<Entity, Active, Added<C>>(&mut probe, |_| flipped = true);
    flipped
}

fn component_written<C: Component>(world: &World, entity: Entity, read: ChangeRead) -> bool {
    read.after() != read.through()
        && world
            .component_change_by_id(entity, ComponentTypeId::of::<C>(), read)
            .is_some_and(|change| change.added || change.changed)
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
            Err(error) => tracing::warn!("3D scene auto-bake failed for agent {}: {error}", id.value()),
        }
    }
}

#[cfg(test)]
#[path = "../tests/systems/auto_bake.rs"]
mod tests;
