use crate::cloud_shadows::volume::Volume;
use acacia_gpu::{GpuDevice, TextureStore};

fn qualify(gpu: &GpuDevice) {
    let mut original_store = TextureStore::new();
    let mut volume = Volume::new(gpu, &mut original_store, 2).unwrap();
    let original_handle = volume.handle;
    let retained = volume.texture.clone();

    // A recreated store starts the same slot generation; format and extent
    // cannot distinguish the foreign allocation occupying the old handle.
    let mut recreated_store = TextureStore::new();
    let foreign = Volume::new(gpu, &mut recreated_store, 2).unwrap();
    assert_eq!(foreign.handle, original_handle);
    assert_eq!(foreign.texture.format(), retained.format());
    assert_eq!(foreign.texture.size(), retained.size());
    assert_ne!(foreign.texture, retained);

    volume.retire(&mut recreated_store);
    assert_eq!(
        recreated_store.texture(foreign.handle).unwrap(),
        &foreign.texture,
        "retiring an old cache cannot release a foreign reused handle"
    );
    volume.retain_in(&mut recreated_store);
    assert_ne!(volume.handle, foreign.handle);
    assert_eq!(
        recreated_store.texture(volume.handle).unwrap(),
        &retained,
        "recreated stores must import the retained physical allocation"
    );
    let reimported_handle = volume.handle;
    volume.retain_in(&mut recreated_store);
    assert_eq!(volume.handle, reimported_handle);

    // Neither releasing an import nor replacing a cache destroys allocations
    // still retained by another owner or an encoded bind group.
    assert_eq!(original_store.texture(original_handle).unwrap(), &retained);
    original_store.release(original_handle).unwrap();
    assert!(original_store.texture(original_handle).is_err());
    assert_eq!(
        recreated_store.texture(reimported_handle).unwrap(),
        &retained
    );
    let replacement = Volume::new(gpu, &mut recreated_store, 4).unwrap();
    volume.retire(&mut recreated_store);
    assert!(recreated_store.texture(reimported_handle).is_err());
    assert_eq!(
        recreated_store.texture(foreign.handle).unwrap(),
        &foreign.texture
    );
    assert_eq!(
        recreated_store.texture(replacement.handle).unwrap(),
        &replacement.texture
    );
    let bytes = crate::gpu_tests::read_texture_bytes(gpu, &retained, 0, retained.size(), 4);
    assert_eq!(
        bytes.len(),
        2 * 2 * 2 * 4,
        "the released cache allocation must remain usable by the GPU"
    );
}

#[test]
fn recreated_store_and_cache_resize_preserve_foreign_and_retained_allocations() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    qualify(&gpu);
}

#[test]
fn portable_recreated_store_and_cache_resize_preserve_foreign_and_retained_allocations() {
    let Some(gpu) = crate::gpu_tests::portable_gpu() else {
        return;
    };
    qualify(&gpu);
}
