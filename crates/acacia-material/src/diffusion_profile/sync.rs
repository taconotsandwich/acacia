use std::collections::HashSet;

use acacia_ecs::World;
use acacia_loader::AssetServer;

use super::{DiffusionProfile, DiffusionProfileTable, DIFFUSION_PROFILE_SLOTS};
use crate::{MaterialStore, PbrMaterial};

/// Refresh the one stable table before material bindings are prepared.
pub(crate) fn sync_diffusion_profiles(world: &mut World) {
    let Some(materials) = world.get_resource::<MaterialStore>() else {
        return;
    };
    let mut handles: Vec<_> = materials
        .iter()
        .filter_map(|(_, material)| material.as_any().downcast_ref::<PbrMaterial>())
        .filter(|material| material.validate_subsurface().is_ok())
        .filter_map(|material| material.diffusion_profile.clone())
        .collect();
    handles.sort_unstable_by_key(|handle| handle.id().uuid().as_u128());
    handles.dedup_by_key(|handle| handle.id());
    drop(materials);
    let Some(mut table) = world.remove_resource::<DiffusionProfileTable>() else {
        return;
    };
    let live: HashSet<_> = handles.iter().map(|handle| handle.id()).collect();
    let retired: Vec<_> = (1..DIFFUSION_PROFILE_SLOTS as u8)
        .filter_map(|slot| table.profile(slot).map(|(id, _)| id))
        .filter(|id| !live.contains(id))
        .collect();
    for id in retired {
        table.remove(id);
    }
    let server = world.get_resource::<AssetServer>();
    for handle in handles {
        let canonical = server
            .as_ref()
            .and_then(|server| {
                server
                    .get_handle::<DiffusionProfile>(handle.id())
                    .or_else(|| {
                        server
                            .has_catalog_entry(handle.id())
                            .then(|| server.load::<DiffusionProfile>(handle.id()))
                    })
            })
            .unwrap_or(handle);
        if let Some(profile) = canonical.get().filter(|profile| profile.validate().is_ok()) {
            table.insert(canonical.id(), *profile);
        }
    }
    drop(server);
    world.insert_resource(table);
    super::gpu::upload_profiles(world);
}

#[cfg(test)]
#[path = "../tests/diffusion_profile/sync.rs"]
mod tests;
