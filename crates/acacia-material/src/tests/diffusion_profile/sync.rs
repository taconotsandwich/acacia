use super::*;
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_render3d::MaterialId;

#[test]
fn ready_reload_and_retirement_keep_one_stable_profile_table() {
    let mut world = World::new();
    world.insert_resource(MaterialStore::new());
    world.insert_resource(DiffusionProfileTable::new());
    let handle = Handle::<DiffusionProfile>::new(AssetId::new());
    let material = MaterialId(AssetId::new());
    world.resource_mut::<MaterialStore>().insert(
        material,
        PbrMaterial {
            diffusion_profile: Some(handle.clone()),
            ..Default::default()
        },
    );
    sync_diffusion_profiles(&mut world);
    assert!(world.resource::<DiffusionProfileTable>().is_empty());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(
        &handle,
        DiffusionProfile::default()
    ));
    sync_diffusion_profiles(&mut world);
    let slot = world.resource::<DiffusionProfileTable>().slot(handle.id());
    assert_ne!(slot, 0);
    sync_diffusion_profiles(&mut world);
    assert_eq!(world.resource::<DiffusionProfileTable>().slot(handle.id()), slot);
    let updated = DiffusionProfile {
        scatter_distance: 0.004,
        ..Default::default()
    };
    assert!(acacia_loader::engine::handle_reload_with(&handle, updated));
    sync_diffusion_profiles(&mut world);
    assert_eq!(
        world.resource::<DiffusionProfileTable>().profile(slot),
        Some((handle.id(), &updated))
    );
    world.resource_mut::<MaterialStore>().remove(material);
    sync_diffusion_profiles(&mut world);
    assert_eq!(world.resource::<DiffusionProfileTable>().slot(handle.id()), 0);
}
