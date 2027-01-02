use acacia_core::engine::EntityBits;
use acacia_core::{Entity, MaterialPipelineKind};
use acacia_ecs::{ChangeRead, ComponentTypeId, World};
use acacia_render3d::engine::{
    MaterialBindingLayouts, MaterialOverrideEntry, MaterialOverrideIndex, MaterialOverrideValue,
    MaterialOverridesState, world_renderer_material,
};
use acacia_render3d::{BillboardRenderer, Decal, InstanceTable, MaterialOverrides, MeshRenderer, ObjectUniformTable};

use super::*;
use crate::material::{MaterialIdentity, MaterialUniforms};
use crate::project_material::{AuthoredMaterialGpuStore, AuthoredMaterialStore};
use crate::{LitMaterial, PbrMaterial, StylizedMaterial, UnlitMaterial};

/// Pack a derived built-in material's uniform block for [`ObjectUniformTable`].
/// Texture-ready flags and lobe/double-sided/profile bits come from the shared
/// group-3 uniform buffer in WGSL, so no texture resolution is needed here.
fn pack_builtin_uniforms(derived: &dyn Material) -> Option<MaterialUniforms> {
    match derived.pipeline_kind() {
        MaterialPipelineKind::Unlit => Some(MaterialUniforms::Unlit(
            derived.as_any().downcast_ref::<UnlitMaterial>()?.to_uniforms(),
        )),
        MaterialPipelineKind::Lit => Some(MaterialUniforms::Lit(
            derived.as_any().downcast_ref::<LitMaterial>()?.to_uniforms(),
        )),
        MaterialPipelineKind::Pbr => {
            let material = derived.as_any().downcast_ref::<PbrMaterial>()?;
            let mut uniforms = material.to_uniforms();
            if material.diffusion_profile.is_some() {
                uniforms.subsurface_mask = material.subsurface_mask;
                uniforms.subsurface_thickness = material.subsurface_thickness;
            }
            Some(MaterialUniforms::Pbr(uniforms))
        }
        MaterialPipelineKind::Stylized => Some(MaterialUniforms::Stylized(
            derived.as_any().downcast_ref::<StylizedMaterial>()?.to_uniforms(),
        )),
    }
}

/// True when `overrides` has at least one texture override (requiring a
/// per-object group-3 bind group instead of [`ObjectUniformTable`]).
fn has_texture_override(overrides: &[MaterialOverrideEntry]) -> bool {
    overrides
        .iter()
        .any(|entry| matches!(entry.value(), MaterialOverrideValue::Texture(_)))
}

/// Components whose mutation can change an entity's override routing or values.
fn watched_components() -> [ComponentTypeId; 4] {
    [
        ComponentTypeId::of::<MaterialOverrides>(),
        ComponentTypeId::of::<MeshRenderer>(),
        ComponentTypeId::of::<BillboardRenderer>(),
        ComponentTypeId::of::<Decal>(),
    ]
}

fn collect_changed_entities(world: &World, read: ChangeRead) -> Vec<Entity> {
    let mut changed = Vec::new();
    for type_id in watched_components() {
        changed.extend(
            world
                .iter_component_changes_by_id(type_id, read)
                .map(|change| change.entity),
        );
    }
    changed.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
    changed.dedup();
    changed
}

/// PreRender system, after `sync_instance_table`, `prepare_authored_material_gpu`,
/// and `bind_material_overrides`, and before draw lists are collected: write
/// uniform-only built-in overrides into the shared [`ObjectUniformTable`]
/// (stamping their slot into [`InstanceTable`]), and maintain per-object
/// group-3 bind groups in [`ObjectMaterialStore`] for texture overrides and
/// authored materials. Decals pack their overrides when building decal uniforms.
pub(crate) fn prepare_object_materials(world: &mut World) {
    let overridden = world
        .get_resource::<MaterialOverrideIndex>()
        .is_some_and(|index| !index.entities().is_empty());
    let (index_rev, mat_rev, authored_rev, incremental) = {
        let Some(store) = world.get_resource::<ObjectMaterialStore>() else {
            return;
        };
        let held_objects = !store.entries.is_empty();
        let held_table = !store.table_entries.is_empty();
        if !overridden && !held_objects && !held_table {
            return;
        }
        let index_rev = world
            .get_resource::<MaterialOverrideIndex>()
            .map_or(0, |index| index.revision());
        let mat_rev = world
            .get_resource::<MaterialStore>()
            .map_or(0, |materials| materials.revision());
        let authored_rev = world
            .get_resource::<AuthoredMaterialStore>()
            .map_or(0, |authored| authored.revision());
        let revs_match = store.initialized
            && index_rev == store.last_index_revision
            && mat_rev == store.last_material_revision
            && authored_rev == store.last_authored_revision;
        if revs_match && !held_objects {
            let read = world.change_read(&store.reader);
            let changed = collect_changed_entities(world, read);
            if changed.is_empty() {
                return;
            }
            (index_rev, mat_rev, authored_rev, Some((changed, read.through())))
        } else {
            (index_rev, mat_rev, authored_rev, None)
        }
    };

    if world.get_resource::<GpuDevice>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BindGroupStore>().is_none()
        || world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<SamplerCache>().is_none()
        || world.get_resource::<MaterialBindGroupStore>().is_none()
        || world.get_resource::<DefaultMaterialBindGroups>().is_none()
    {
        return;
    }

    let max_binding_size = world.resource::<GpuDevice>().limits().max_storage_buffer_binding_size;
    let Some(mut store) = world.remove_resource::<ObjectMaterialStore>() else {
        return;
    };
    let mut uniform_table = world.remove_resource::<ObjectUniformTable>();
    let mut instance_table = world.remove_resource::<InstanceTable>();

    let read_through = match incremental {
        Some((changed, through)) => {
            for entity in changed {
                let outcome = update_single_entity(
                    world,
                    entity,
                    max_binding_size,
                    &mut store,
                    uniform_table.as_mut(),
                    instance_table.as_mut(),
                );
                if outcome != EntityRoute::Table {
                    remove_from_table(entity, &mut store, uniform_table.as_mut(), instance_table.as_mut());
                }
            }
            through
        }
        None => {
            let read = world.change_read(&store.reader);
            let (live_table, live_objects) = update_all_objects(
                world,
                max_binding_size,
                &mut store,
                uniform_table.as_mut(),
                instance_table.as_mut(),
            );
            let dropped_table: Vec<Entity> = store
                .table_entries
                .keys()
                .copied()
                .filter(|entity| !live_table.contains(entity))
                .collect();
            for entity in dropped_table {
                remove_from_table(entity, &mut store, uniform_table.as_mut(), instance_table.as_mut());
            }
            let any_dropped_object = store.entries.keys().any(|entity| !live_objects.contains(entity));
            if any_dropped_object {
                let mut buffers = world.remove_resource::<BufferStore>().unwrap();
                let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
                store.entries.retain(|entity, object| {
                    let keep = live_objects.contains(entity);
                    if !keep {
                        object.release(&mut buffers, &mut bind_groups);
                    }
                    keep
                });
                world.insert_resource(buffers);
                world.insert_resource(bind_groups);
            }
            read.through()
        }
    };

    if let Some(table) = uniform_table {
        world.insert_resource(table);
    }
    if let Some(table) = instance_table {
        world.insert_resource(table);
    }

    if !store.entries.is_empty() {
        for (entity, object) in &mut store.entries {
            object.resolve_refs(world, *entity);
        }
        let gpu = world.remove_resource::<GpuDevice>().unwrap();
        let mut buffers = world.remove_resource::<BufferStore>().unwrap();
        let mut bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
        let mut textures = world.remove_resource::<TextureStore>().unwrap();
        let mut samplers = world.remove_resource::<SamplerCache>().unwrap();
        let mut materials = world.remove_resource::<MaterialBindGroupStore>().unwrap();
        {
            let defaults = world.resource::<DefaultMaterialBindGroups>();
            let profiles = world.get_resource::<crate::DiffusionProfileTable>();
            let authored = world.get_resource::<AuthoredMaterialStore>();
            let authored_gpu = world.get_resource::<AuthoredMaterialGpuStore>();
            let mut resources = ObjectGpuResources {
                gpu: &gpu,
                buffers: &mut buffers,
                bind_groups: &mut bind_groups,
                textures: &mut textures,
                samplers: &mut samplers,
                materials: &mut materials,
                defaults: &defaults,
                profiles: profiles.as_deref(),
                authored: authored.as_deref(),
                authored_gpu: authored_gpu.as_deref(),
            };
            for (entity, object) in &mut store.entries {
                object.prepare(*entity, &mut resources);
            }
        }
        world.insert_resource(gpu);
        world.insert_resource(buffers);
        world.insert_resource(bind_groups);
        world.insert_resource(textures);
        world.insert_resource(samplers);
        world.insert_resource(materials);
    }

    store.reader.advance_to(read_through);
    store.last_index_revision = index_rev;
    store.last_material_revision = mat_rev;
    store.last_authored_revision = authored_rev;
    store.initialized = true;
    world.insert_resource(store);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntityRoute {
    None,
    Table,
    Object,
}

fn remove_from_table(
    entity: Entity,
    store: &mut ObjectMaterialStore,
    uniform_table: Option<&mut ObjectUniformTable>,
    instance_table: Option<&mut InstanceTable>,
) {
    if store.table_entries.remove(&entity).is_some() {
        if let Some(table) = uniform_table {
            table.remove(entity);
        }
        if let Some(instances) = instance_table {
            instances.set_override_slot(entity, 0);
        }
    }
}

/// Update one entity into either [`ObjectUniformTable`] or `store.entries`.
pub(super) fn update_single_entity(
    world: &World,
    entity: Entity,
    max_binding_size: u64,
    store: &mut ObjectMaterialStore,
    uniform_table: Option<&mut ObjectUniformTable>,
    instance_table: Option<&mut InstanceTable>,
) -> EntityRoute {
    if world.get_component::<Decal>(entity).is_some() {
        return EntityRoute::None;
    }
    let Ok(material) = world_renderer_material(world, entity) else {
        return EntityRoute::None;
    };
    let Some(layouts) = world.get_resource::<MaterialBindingLayouts>() else {
        return EntityRoute::None;
    };
    let (Some(layout), Some(overrides)) = (
        layouts.layout(material),
        world.get_component::<MaterialOverrides>(entity),
    ) else {
        return EntityRoute::None;
    };
    let overrides = MaterialOverridesState::of(&overrides).drawn_entries(layout.signature());
    if overrides.is_empty() {
        return EntityRoute::None;
    }
    let materials = world.get_resource::<MaterialStore>();
    let authored = world.get_resource::<AuthoredMaterialStore>();
    let source = if let Some(asset) = authored.as_deref().and_then(|store| store.get(material)) {
        MaterialSource::Authored(asset)
    } else if let Some(materials) = materials.as_deref()
        && let (Some(value), Some(identity)) = (materials.material(material), materials.identity(material))
    {
        MaterialSource::Builtin(value, identity)
    } else {
        return EntityRoute::None;
    };

    if let MaterialSource::Builtin(value, ref identity) = source
        && !has_texture_override(overrides)
        && let Some(uniform_table) = uniform_table
    {
        if let Some(slot) = update_table_entry(
            entity,
            material,
            value,
            identity,
            overrides,
            max_binding_size,
            &mut store.table_entries,
            uniform_table,
        ) {
            if let Some(instances) = instance_table {
                instances.set_override_slot(entity, slot);
            }
            return EntityRoute::Table;
        }
        // Table capacity exceeded: fall back to a per-object bind group.
        remove_from_table(entity, store, Some(uniform_table), instance_table);
    }

    let existed = store.entries.contains_key(&entity);
    let object = store
        .entries
        .entry(entity)
        .or_insert_with(|| ObjectMaterial::new(material));
    if object.update(material, &source, overrides).is_some() {
        EntityRoute::Object
    } else {
        if !existed {
            store.entries.remove(&entity);
        }
        EntityRoute::None
    }
}

#[allow(clippy::too_many_arguments)]
fn update_table_entry(
    entity: Entity,
    material: MaterialId,
    source: &dyn Material,
    identity: &MaterialIdentity,
    overrides: &[MaterialOverrideEntry],
    max_binding_size: u64,
    table_entries: &mut HashMap<Entity, TableEntry>,
    uniform_table: &mut ObjectUniformTable,
) -> Option<u32> {
    if let Some(entry) = table_entries.get_mut(&entity) {
        if entry.material == material && entry.identity == *identity && entry.overrides == overrides {
            return uniform_table.slot_of(entity);
        }
        let mut derived = Some(std::mem::replace(
            &mut entry.derived,
            Box::new(UnlitMaterial::default()),
        ));
        copy_material(&mut derived, source)?;
        let mut derived = derived?;
        apply_builtin_uniforms(derived.as_mut(), source, overrides);
        let uniforms = pack_builtin_uniforms(derived.as_ref())?;
        let slot = uniform_table.set(entity, uniforms.bytes(), max_binding_size)?;
        entry.material = material;
        entry.identity = identity.clone();
        entry.overrides.clear();
        entry.overrides.extend_from_slice(overrides);
        entry.derived = derived;
        return Some(slot);
    }

    let mut derived = None;
    copy_material(&mut derived, source)?;
    let mut derived = derived?;
    apply_builtin_uniforms(derived.as_mut(), source, overrides);
    let uniforms = pack_builtin_uniforms(derived.as_ref())?;
    let slot = uniform_table.set(entity, uniforms.bytes(), max_binding_size)?;
    table_entries.insert(
        entity,
        TableEntry {
            material,
            identity: identity.clone(),
            overrides: overrides.to_vec(),
            derived,
        },
    );
    Some(slot)
}

/// Bring every renderer that draws overrides up to date, returning the entity
/// sets kept in [`ObjectUniformTable`] and `store.entries`.
fn update_all_objects(
    world: &World,
    max_binding_size: u64,
    store: &mut ObjectMaterialStore,
    mut uniform_table: Option<&mut ObjectUniformTable>,
    mut instance_table: Option<&mut InstanceTable>,
) -> (HashSet<Entity>, HashSet<Entity>) {
    let mut live_table = HashSet::new();
    let mut live_objects = HashSet::new();
    let entities: Vec<Entity> = world
        .get_resource::<MaterialOverrideIndex>()
        .map(|index| index.entities().to_vec())
        .unwrap_or_default();
    for entity in entities {
        match update_single_entity(
            world,
            entity,
            max_binding_size,
            store,
            uniform_table.as_deref_mut(),
            instance_table.as_deref_mut(),
        ) {
            EntityRoute::Table => {
                live_table.insert(entity);
            }
            EntityRoute::Object => {
                live_objects.insert(entity);
            }
            EntityRoute::None => {}
        }
    }
    (live_table, live_objects)
}
