use super::*;
use crate::test_helpers::try_init_gpu;

#[test]
fn create_buffer() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = BufferStore::new();
    let handle = store.create(
        &gpu,
        &BufferDescriptor {
            label: "test",
            size: 256,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        },
    );
    assert!(store.get(handle).is_ok());
}

#[test]
fn create_init_and_write() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = BufferStore::new();
    let data = [1u8, 2, 3, 4];
    let handle = store.create_init(
        &gpu,
        "init",
        &data,
        BufferUsages::VERTEX | BufferUsages::COPY_DST,
    );
    assert!(store.write(&gpu, handle, 0, &[5, 6, 7, 8]).is_ok());
}

#[test]
fn destroy_and_stale_handle() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = BufferStore::new();
    let handle = store.create(
        &gpu,
        &BufferDescriptor {
            label: "temp",
            size: 64,
            usage: BufferUsages::STORAGE,
        },
    );
    store.destroy(handle).unwrap();
    assert!(store.get(handle).is_err());
}
