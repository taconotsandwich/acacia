use super::*;
use acacia_light3d::IblPrefilteredEnv;

#[derive(Clone)]
pub(super) enum ProbeImage {
    Baked(Arc<ReflectionProbeData>),
    Realtime(Arc<IblPrefilteredEnv>),
}

impl ProbeImage {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Baked(a), Self::Baked(b)) => Arc::ptr_eq(a, b),
            (Self::Realtime(a), Self::Realtime(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// Baked catalog outputs and completed runtime captures share one table and atlas.
pub(crate) fn prepare(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| cache.library().clone())
    else {
        return;
    };
    let mut state = world.remove_resource::<ReflectionState>().unwrap_or_default();
    if state.device != Some(gpu.id()) {
        state.runtime.retire_target(world);
        state = ReflectionState {
            device: Some(gpu.id()),
            ..Default::default()
        };
        world.remove_resource::<ReflectionLighting>();
    }
    let result = prepare_images(world, &gpu, &shaders, &mut state);
    world.insert_resource(state);
    if let Err(error) = result {
        tracing::warn!("reflection preparation failed: {error}");
    }
}

fn prepare_images(
    world: &mut World,
    gpu: &GpuDevice,
    shaders: &acacia_shader::ShaderLibrary,
    state: &mut ReflectionState,
) -> Result<(), acacia_shader::ShaderError> {
    let server = world.get_resource::<AssetServer>();
    let mut candidates = Vec::new();
    world.query_each::<(Entity, &ReflectionProbe, &WorldTransform3D, Option<&NodeInstanceSource>), Active, ()>(
        |(entity, probe, transform, source)| {
            if !valid(probe, transform) {
                return;
            }
            let (handle, image) = match probe.mode() {
                ReflectionProbeMode::Baked => {
                    let (Some(server), Some(source)) = (server.as_deref(), source) else {
                        return;
                    };
                    let path = source
                        .asset_id
                        .and_then(|id| server.id_to_path(id))
                        .or_else(|| (!source.source_path.is_empty()).then(|| source.source_path.clone()));
                    let Some(path) = path else {
                        return;
                    };
                    let key = ReflectionProbeData::baked_path(Path::new(&path), source.source_node);
                    let Ok(handle) = server.load_key::<ReflectionProbeData>(&key.to_string_lossy()) else {
                        return;
                    };
                    let Some(data) = handle.get() else {
                        return;
                    };
                    (Some(handle), ProbeImage::Baked(data))
                }
                ReflectionProbeMode::Realtime => {
                    let Some(image) = state.runtime.completed(entity) else {
                        return;
                    };
                    (None, ProbeImage::Realtime(image))
                }
                _ => return,
            };
            candidates.push((
                probe.clone(),
                *transform,
                LoadedProbe {
                    entity,
                    _handle: handle,
                    image,
                },
            ));
        },
    );
    drop(server);
    candidates.sort_by_key(|(probe, _, loaded)| (std::cmp::Reverse(probe.importance()), loaded.entity));
    candidates.truncate(MAX_REFLECTION_PROBES);
    if candidates.is_empty() {
        world.remove_resource::<ReflectionLighting>();
        state.loaded.clear();
        state.table = GpuReflectionTable::default();
        return Ok(());
    }
    let mut table = GpuReflectionTable {
        count: candidates.len() as u32,
        ..Default::default()
    };
    for (index, (probe, transform, _)) in candidates.iter().enumerate() {
        table.probes[index] = record(probe, transform, index as i32 + 1);
    }
    let same_slots = state.loaded.len() == candidates.len()
        && state
            .loaded
            .iter()
            .zip(&candidates)
            .all(|(old, (_, _, new))| old.entity == new.entity);
    let same_images = same_slots
        && state
            .loaded
            .iter()
            .zip(&candidates)
            .all(|(old, (_, _, new))| old.image.same(&new.image));
    let same_table = bytemuck::bytes_of(&state.table) == bytemuck::bytes_of(&table);
    if same_images && same_table && world.get_resource::<ReflectionLighting>().is_some() {
        return Ok(());
    }
    if state.copy.is_none() {
        state.copy = Some(Arc::new(copy::ReflectionCopy::new(gpu, shaders)?));
    }
    let previous = world.get_resource::<ReflectionLighting>();
    let atlas = previous
        .as_deref()
        .filter(|_| same_slots)
        .map(|lighting| Arc::clone(&lighting.atlas));
    drop(previous);
    let fresh = atlas.is_none();
    let atlas = match atlas {
        Some(atlas) => atlas,
        None => Arc::new(atlas::ReflectionAtlas::new(
            gpu,
            candidates.len(),
            Arc::clone(state.copy.as_ref().unwrap()),
        )?),
    };
    let mut local_groups = Vec::new();
    for (index, (_, _, candidate)) in candidates.iter().enumerate() {
        match &candidate.image {
            ProbeImage::Baked(data) => {
                if fresh
                    || !state
                        .loaded
                        .get(index)
                        .is_some_and(|old| old.entity == candidate.entity && old.image.same(&candidate.image))
                {
                    atlas.upload(gpu, index as u32 + 1, data)?;
                }
            }
            ProbeImage::Realtime(image) => local_groups.extend(atlas.copy_groups(
                gpu,
                Some(&image.texture),
                index as u32 + 1,
                acacia_rhi::BindGroupLifetime::Persistent,
            )?),
        }
    }
    let buffer = gpu.create_buffer_init(&api::BufferInitDescriptor {
        label: Some("reflection_probe_table"),
        contents: bytemuck::bytes_of(&table),
        usage: acacia_rhi::BufferUsages::UNIFORM,
    })?;
    world.insert_resource(ReflectionLighting {
        atlas,
        table: buffer,
        count: table.count,
        local_groups,
    });
    state.loaded = candidates.into_iter().map(|(_, _, loaded)| loaded).collect();
    state.table = table;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/reflections/prepare.rs"]
mod tests;
