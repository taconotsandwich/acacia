use std::sync::Mutex;
use std::time::{Duration, Instant};

use acacia_compute_ffi::{
    acacia_compute_buffer_create, acacia_compute_buffer_set_data, acacia_readback_get_data, acacia_readback_poll,
    acacia_readback_release, acacia_readback_request_buffer,
};
use acacia_ecs::World;
use acacia_gpu::compute_buffer::ComputeBufferRegistry;
use acacia_gpu::compute_shader::ComputeShaderRegistry;
use acacia_gpu::readback::ReadbackRegistry;
use acacia_gpu::{BufferStore, GpuDevice, ReadbackStatus};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{Out, out_value};
use acacia_scripting_core::ffi::world_ptr::enter_world;

static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

fn compute_world() -> World {
    let mut world = World::new();
    world.insert_resource(ComputeShaderRegistry::new());
    world.insert_resource(ComputeBufferRegistry::new());
    world.insert_resource(ReadbackRegistry::new());
    world
}

fn create_compute_buffer(count: i32) -> u64 {
    let (status, handle) = out_value(|out| acacia_compute_buffer_create(count, 1, 2, out));
    assert_eq!(status, StatusCode::Ok);
    handle
}

fn set_compute_data(handle: u64, data: &[u8]) -> StatusCode {
    // SAFETY: `data` is `data.len()` readable bytes.
    unsafe { acacia_compute_buffer_set_data(handle, data.as_ptr(), data.len() as i32) }
}

#[test]
fn compute_readback_roundtrips_an_unaligned_buffer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut world = compute_world();
    world.insert_resource(gpu);
    world.insert_resource(BufferStore::new());

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let buffer_handle = create_compute_buffer(3);
            let source = [4_u8, 5, 6];
            assert_eq!(set_compute_data(buffer_handle, &source), StatusCode::Ok);

            let mut readback_handle = 0_u64;
            let status = acacia_readback_request_buffer(buffer_handle, Out::from(&mut readback_handle));
            assert_eq!(status, StatusCode::Ok);
            scope.with_mut(|world| assert!(world.get_resource::<GpuDevice>().is_some()));
            scope.with_mut(|world| assert!(world.get_resource::<BufferStore>().is_some()));

            // Completion is signalled by the registry's readback worker thread,
            // so a fixed spin count can exhaust before that thread is scheduled
            // when the host is saturated. Wait on a generous wall-clock deadline
            // instead; the polls below still drive device progress each pass.
            let deadline = Instant::now() + Duration::from_secs(30);
            let readback_status = loop {
                scope.with_mut(|world| {
                    world
                        .resource::<GpuDevice>()
                        .poll_wait()
                        .expect("readback submission completes")
                });
                let mut polled = 0_u8;
                let status = acacia_readback_poll(readback_handle, Out::from(&mut polled));
                assert_eq!(status, StatusCode::Ok);
                scope.with_mut(|world| {
                    assert!(world.get_resource::<GpuDevice>().is_some());
                    assert!(world.get_resource::<BufferStore>().is_some());
                });
                if polled != ReadbackStatus::Pending as u8 || Instant::now() >= deadline {
                    break polled;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(readback_status, ReadbackStatus::Done as u8);

            let mut output = [0_u8; 3];
            // SAFETY: `output` is `output.len()` writable bytes.
            let status = unsafe { acacia_readback_get_data(readback_handle, output.as_mut_ptr(), output.len() as i32) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(output, source);
            assert_eq!(acacia_readback_release(readback_handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    let _ = world.remove_resource::<BufferStore>();
    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("readback GPU resources retire");
    }
}
