#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ManagedDetachIntent {
    pub(super) entity: acacia_core::Entity,
    pub(super) entity_bits: u64,
    pub(super) script_type_id: acacia_scripting_core::ScriptTypeId,
    pub(super) is_live: bool,
    attachment_identity: u64,
    insertion_sequence: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ManagedScriptTopologyIdentity {
    Live(u64),
    Placeholder(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ManagedScriptTopology {
    entity: acacia_core::Entity,
    entity_bits: u64,
    script_type_id: acacia_scripting_core::ScriptTypeId,
    identity: ManagedScriptTopologyIdentity,
}

impl ManagedScriptTopology {
    pub(super) fn live(
        entity: acacia_core::Entity,
        entity_bits: u64,
        script_type_id: acacia_scripting_core::ScriptTypeId,
        attachment_identity: u64,
    ) -> Self {
        Self {
            entity,
            entity_bits,
            script_type_id,
            identity: ManagedScriptTopologyIdentity::Live(attachment_identity),
        }
    }
}

/// Holds the world borrow for the length of a play teardown, so every
/// teardown step reaches the world through this guard.
struct ManagedPlayTeardownGuard<'w> {
    world: Option<&'w mut acacia_ecs::World>,
}

impl<'w> ManagedPlayTeardownGuard<'w> {
    fn enter(
        world: &'w mut acacia_ecs::World,
        targets: &[(acacia_core::Entity, acacia_scripting_core::ScriptTypeId)],
    ) -> Result<Self, String> {
        if let Some(active) =
            world.get_resource::<acacia_scripting_core::managed_dispatch::ActiveManagedDispatchSerial>()
        {
            return Err(format!(
                "managed play teardown cannot reenter active dispatch {}",
                active.get()
            ));
        }
        acacia_script_cs::systems::begin_managed_play_teardown(world, targets).map_err(str::to_owned)?;
        Ok(Self { world: Some(world) })
    }

    fn world(&mut self) -> &mut acacia_ecs::World {
        self.world
            .as_deref_mut()
            .expect("managed play teardown guard holds its world until it ends")
    }

    fn finish(mut self) -> &'w mut acacia_ecs::World {
        let world = self
            .world
            .take()
            .expect("managed play teardown guard holds its world until it ends");
        acacia_script_cs::systems::end_managed_play_teardown(world);
        world
    }
}

impl Drop for ManagedPlayTeardownGuard<'_> {
    fn drop(&mut self) {
        if let Some(world) = self.world.take() {
            acacia_script_cs::systems::end_managed_play_teardown(world);
        }
    }
}

pub(super) fn managed_entity_bits(entity: acacia_core::Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

impl ManagedDetachIntent {
    fn topology(&self) -> ManagedScriptTopology {
        ManagedScriptTopology {
            entity: self.entity,
            entity_bits: self.entity_bits,
            script_type_id: self.script_type_id,
            identity: if self.is_live {
                ManagedScriptTopologyIdentity::Live(self.attachment_identity)
            } else {
                ManagedScriptTopologyIdentity::Placeholder(self.insertion_sequence)
            },
        }
    }
}

pub(super) fn collect_managed_detach_intents(world: &acacia_ecs::World) -> Option<Vec<ManagedDetachIntent>> {
    let store = world.get_resource::<acacia_scripting_core::ManagedScriptStore>()?;
    let script_types = world.get_resource::<acacia_scripting_core::ScriptTypeMap>();
    let mut intents = store
        .iter()
        .map(|(entity, script_type_id, entry)| ManagedDetachIntent {
            entity,
            entity_bits: managed_entity_bits(entity),
            script_type_id,
            is_live: entry.slot().gc_handle != 0,
            attachment_identity: entry.attachment_identity(),
            insertion_sequence: entry.insertion_sequence(),
        })
        .collect::<Vec<_>>();
    intents.sort_by_key(|intent| {
        match script_types
            .as_ref()
            .and_then(|script_types| script_types.dispatch_registration_index(intent.script_type_id))
        {
            Some(index) => (false, u64::from(index), 0),
            None => (true, 0, intent.script_type_id.value()),
        }
    });
    Some(intents)
}

pub(super) fn preflight_live_managed_scripts(
    world: &acacia_ecs::World,
    scripts: impl IntoIterator<Item = ManagedScriptTopology>,
    require_registered: bool,
) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for topology in scripts {
        if !seen.insert((topology.entity, topology.script_type_id)) {
            return Err(format!(
                "duplicate managed script detach entity={:#x} type={:#x}",
                topology.entity_bits,
                topology.script_type_id.value()
            ));
        }
        validate_managed_script_topology(world, topology, require_registered)?;
    }
    Ok(())
}

pub(super) fn validate_managed_script_topology(
    world: &acacia_ecs::World,
    topology: ManagedScriptTopology,
    require_registered: bool,
) -> Result<(), String> {
    if topology.entity_bits != managed_entity_bits(topology.entity) {
        return Err(format!(
            "managed script detach entity identity changed for entity={:#x} type={:#x}",
            topology.entity_bits,
            topology.script_type_id.value()
        ));
    }
    if !world.is_alive(topology.entity) {
        return Err(format!(
            "managed script detach entity is dead entity={:#x} type={:#x}",
            topology.entity_bits,
            topology.script_type_id.value()
        ));
    }
    if require_registered {
        let script_types = world
            .get_resource::<acacia_scripting_core::ScriptTypeMap>()
            .ok_or_else(|| "no managed script type registry is loaded".to_string())?;
        if !script_types.is_registered(topology.script_type_id) {
            return Err(format!(
                "live managed script type {:#x} is not registered",
                topology.script_type_id.value()
            ));
        }
    }
    let store = world
        .get_resource::<acacia_scripting_core::ManagedScriptStore>()
        .ok_or_else(|| {
            format!(
                "managed script disappeared before detach entity={:#x} type={:#x}",
                topology.entity_bits,
                topology.script_type_id.value()
            )
        })?;
    let entry = store.get(topology.entity, topology.script_type_id).ok_or_else(|| {
        format!(
            "managed script disappeared before detach entity={:#x} type={:#x}",
            topology.entity_bits,
            topology.script_type_id.value()
        )
    })?;
    if entry.slot().entity_bits != topology.entity_bits {
        return Err(format!(
            "managed script slot entity mismatch before detach entity={:#x} type={:#x}",
            topology.entity_bits,
            topology.script_type_id.value()
        ));
    }
    match topology.identity {
        ManagedScriptTopologyIdentity::Live(attachment_identity) => {
            if entry.slot().gc_handle == 0 {
                return Err(format!(
                    "managed script is no longer live before detach entity={:#x} type={:#x}",
                    topology.entity_bits,
                    topology.script_type_id.value()
                ));
            }
            if attachment_identity == 0 || entry.attachment_identity() != attachment_identity {
                return Err(format!(
                    "managed script attachment identity changed before detach entity={:#x} type={:#x}",
                    topology.entity_bits,
                    topology.script_type_id.value()
                ));
            }
        }
        ManagedScriptTopologyIdentity::Placeholder(insertion_sequence) => {
            if entry.slot().gc_handle != 0 {
                return Err(format!(
                    "managed script placeholder became live before cleanup entity={:#x} type={:#x}",
                    topology.entity_bits,
                    topology.script_type_id.value()
                ));
            }
            if insertion_sequence == 0 || entry.insertion_sequence() != insertion_sequence {
                return Err(format!(
                    "managed script placeholder identity changed before cleanup entity={:#x} type={:#x}",
                    topology.entity_bits,
                    topology.script_type_id.value()
                ));
            }
        }
    }
    Ok(())
}

fn ensure_no_live_managed_script_slots(world: &acacia_ecs::World) -> Result<(), String> {
    let Some(store) = world.get_resource::<acacia_scripting_core::ManagedScriptStore>() else {
        return Ok(());
    };
    for (entity, script_type_id, entry) in store.iter() {
        if entry.slot().gc_handle != 0 {
            return Err(format!(
                "managed play teardown left a live script slot entity={:#x} type={:#x}",
                managed_entity_bits(entity),
                script_type_id.value()
            ));
        }
    }
    Ok(())
}

pub(super) fn drain_managed_reference_handles(world: &mut acacia_ecs::World) -> Result<usize, String> {
    let mut result = None;
    super::super::run_registered_script_dispatch_scope(world, |world| {
        result = Some(
            acacia_scripting_core::script_teardown::drain_all_reference_handles(world)
                .map_err(|error| format!("failed to drain managed reference handles: {error}")),
        );
    })
    .map_err(str::to_owned)?;
    result.expect("script dispatch scope omitted managed reference drain")
}

pub(super) fn detach_all_managed_scripts(world: &mut acacia_ecs::World) -> Result<usize, String> {
    let scripts = collect_managed_detach_intents(world).unwrap_or_default();
    preflight_live_managed_scripts(world, scripts.iter().map(ManagedDetachIntent::topology), false)?;
    let targets = scripts
        .iter()
        .map(|intent| (intent.entity, intent.script_type_id))
        .collect::<Vec<_>>();
    let mut teardown_guard = ManagedPlayTeardownGuard::enter(world, &targets)?;
    let mut detach_result = None;
    super::super::run_registered_script_dispatch_scope(teardown_guard.world(), |world| {
        let mut result = scripts.iter().try_for_each(|intent| {
            validate_managed_script_topology(world, intent.topology(), false)?;
            let status = if intent.is_live {
                acacia_script_cs::ffi::script::acacia_script_detach_from_world(
                    world,
                    acacia_script_cs::types::FfiEntity(intent.entity_bits),
                    acacia_script_cs::types::FfiScriptTypeId(intent.script_type_id.value()),
                )
            } else {
                acacia_script_cs::ffi::script::acacia_script_remove_placeholder_from_world(
                    world,
                    acacia_script_cs::types::FfiEntity(intent.entity_bits),
                    acacia_script_cs::types::FfiScriptTypeId(intent.script_type_id.value()),
                )
            };
            if status == acacia_script_cs::StatusCode::Ok {
                Ok(())
            } else {
                Err(format!(
                    "failed to detach managed script entity={:#x} type={:#x}: {status:?}",
                    intent.entity_bits,
                    intent.script_type_id.value()
                ))
            }
        });
        if result.is_ok() {
            result = acacia_scripting_core::script_teardown::drain_all_reference_handles(world)
                .map(|_| ())
                .map_err(|error| format!("failed to drain post-detach managed references: {error}"));
        }
        if result.is_ok() {
            result = ensure_no_live_managed_script_slots(world);
        }
        if result.is_ok()
            && world
                .get_resource::<acacia_scripting_core::ManagedScriptStore>()
                .is_some_and(|store| store.iter().next().is_some())
        {
            result = Err("managed play teardown left managed script storage behind".to_string());
        }
        detach_result = Some(result);
    })
    .map_err(str::to_owned)?;
    detach_result.expect("script dispatch scope omitted managed script detach")?;

    let world = teardown_guard.finish();
    world.remove_resource::<acacia_script_cs::systems::ScriptDispatchIndex>();
    Ok(scripts.len())
}

pub(super) fn detach_managed_script_topologies(
    world: &mut acacia_ecs::World,
    topologies: &[ManagedScriptTopology],
) -> Result<usize, String> {
    preflight_live_managed_scripts(world, topologies.iter().copied(), true)?;
    let targets = topologies
        .iter()
        .map(|topology| (topology.entity, topology.script_type_id))
        .collect::<Vec<_>>();
    let mut teardown_guard = ManagedPlayTeardownGuard::enter(world, &targets)?;
    let mut detach_result = None;
    super::super::run_registered_script_dispatch_scope(teardown_guard.world(), |world| {
        let mut result = topologies.iter().try_for_each(|topology| {
            validate_managed_script_topology(world, *topology, true)?;
            let status = acacia_script_cs::ffi::script::acacia_script_detach_for_reload_from_world(
                world,
                acacia_script_cs::types::FfiEntity(topology.entity_bits),
                acacia_script_cs::types::FfiScriptTypeId(topology.script_type_id.value()),
            );
            if status == acacia_script_cs::StatusCode::Ok {
                Ok(())
            } else {
                Err(format!(
                    "failed to detach managed script entity={:#x} type={:#x}: {status:?}",
                    topology.entity_bits,
                    topology.script_type_id.value()
                ))
            }
        });
        if result.is_ok() {
            result = acacia_scripting_core::script_teardown::drain_all_reference_handles(world)
                .map(|_| ())
                .map_err(|error| format!("failed to drain post-detach managed references: {error}"));
        }
        if result.is_ok() {
            result = ensure_no_live_managed_script_slots(world);
        }
        detach_result = Some(result);
    })
    .map_err(str::to_owned)?;
    detach_result.expect("script dispatch scope omitted managed script detach")?;
    teardown_guard.finish();
    Ok(topologies.len())
}
