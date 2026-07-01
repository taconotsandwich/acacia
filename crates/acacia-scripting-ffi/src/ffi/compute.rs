mod buffers;
mod parameters;
mod shader;
pub use buffers::{
    acacia_compute_buffer_create, acacia_compute_buffer_destroy, acacia_compute_buffer_get_count,
    acacia_compute_buffer_get_data, acacia_compute_buffer_get_stride,
    acacia_compute_buffer_set_data, acacia_readback_get_data, acacia_readback_poll,
    acacia_readback_release, acacia_readback_request_buffer,
};
pub use parameters::{
    acacia_compute_shader_set_buffer, acacia_compute_shader_set_float,
    acacia_compute_shader_set_int, acacia_compute_shader_set_texture,
    acacia_compute_shader_set_vector,
};
pub use shader::{
    acacia_compute_shader_destroy, acacia_compute_shader_dispatch,
    acacia_compute_shader_find_kernel, acacia_compute_shader_load,
};

#[cfg(test)]
mod tests {
    use acacia_ecs::World;
    use acacia_gpu::compute_buffer::ComputeBufferRegistry;
    use acacia_gpu::compute_shader::ComputeShaderRegistry;
    use acacia_gpu::handle::Handle;
    use acacia_gpu::readback::ReadbackRegistry;
    use acacia_gpu::{BufferStore, GpuDevice, ReadbackStatus};
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::StatusCode;
    use std::sync::{Mutex, MutexGuard};

    use super::*;

    static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

    struct WorldPtrTestGuard {
        _lock: MutexGuard<'static, ()>,
    }

    impl WorldPtrTestGuard {
        fn new(world: &mut World) -> Self {
            let lock = WORLD_PTR_LOCK.lock().unwrap();
            set_world_ptr(world as *mut World);
            Self { _lock: lock }
        }
    }

    impl Drop for WorldPtrTestGuard {
        fn drop(&mut self) {
            clear_world_ptr();
        }
    }

    fn setup_world() -> World {
        let mut world = World::new();
        world.insert_resource(ComputeShaderRegistry::new());
        world.insert_resource(ComputeBufferRegistry::new());
        world.insert_resource(ReadbackRegistry::new());
        world
    }

    #[test]
    fn compute_shader_load_preprocesses_source() {
        let mut world = setup_world();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let source = b"
            @compute @workgroup_size(8, 2)
            fn main() {}
        ";
        let mut handle = 0_u64;

        let status = unsafe {
            acacia_compute_shader_load(source.as_ptr(), source.len() as i32, &mut handle)
        };

        assert_eq!(status, StatusCode::Ok);
        let registry = world.resource::<ComputeShaderRegistry>();
        let entry = registry
            .get(unsafe { Handle::from_bits(handle) })
            .expect("shader should be loaded");
        assert_eq!(entry.kernels[0].name, "main");
        assert_eq!(entry.kernels[0].workgroup_size, [8, 2, 1]);
        assert!(entry.module.is_none());
    }

    #[test]
    fn compute_shader_load_rejects_missing_import() {
        let mut world = setup_world();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let source = br#"
            #import "missing.wgsl"
            @compute @workgroup_size(1)
            fn main() {}
        "#;
        let mut handle = 0_u64;

        let status = unsafe {
            acacia_compute_shader_load(source.as_ptr(), source.len() as i32, &mut handle)
        };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(handle, 0);
    }

    #[test]
    fn compute_shader_load_missing_registry_returns_error() {
        let mut world = World::new();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let source = b"@compute @workgroup_size(1)\nfn main() {}";
        let mut handle = 0_u64;

        let status = unsafe {
            acacia_compute_shader_load(source.as_ptr(), source.len() as i32, &mut handle)
        };

        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(handle, 0);
    }

    #[test]
    fn compute_shader_uniform_setters_reject_non_finite_values() {
        let name = b"value";

        let status = unsafe {
            acacia_compute_shader_set_float(123, name.as_ptr(), name.len() as i32, f32::NAN)
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe {
            acacia_compute_shader_set_vector(
                123,
                name.as_ptr(),
                name.len() as i32,
                0.0,
                f32::INFINITY,
                0.0,
                1.0,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn readback_ffi_requires_gpu_resources() {
        let mut world = setup_world();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let mut buffer_handle = 0_u64;
        let status =
            unsafe { acacia_compute_buffer_create(4, 1, 2, &mut buffer_handle as *mut u64) };
        assert_eq!(status, StatusCode::Ok);

        let source = [9_u8, 8, 7, 6];
        let status = unsafe {
            acacia_compute_buffer_set_data(buffer_handle, source.as_ptr(), source.len() as i32)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut readback_handle = 0_u64;
        let status = unsafe {
            acacia_readback_request_buffer(buffer_handle, &mut readback_handle as *mut u64)
        };
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(readback_handle, 0);
    }

    #[test]
    fn readback_ffi_rejects_invalid_arguments() {
        let mut world = setup_world();
        let _guard = WorldPtrTestGuard::new(&mut world);
        let mut readback_status = 0_u8;
        let mut output = [0_u8; 4];

        let status = unsafe { acacia_readback_request_buffer(123, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let mut readback_handle = 0_u64;
        let status =
            unsafe { acacia_readback_request_buffer(123, &mut readback_handle as *mut u64) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_poll(123, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_poll(123, &mut readback_status as *mut u8) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_get_data(123, std::ptr::null_mut(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_get_data(123, output.as_mut_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let status = unsafe { acacia_readback_get_data(123, output.as_mut_ptr(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(acacia_readback_release(123), StatusCode::InvalidArgument);
    }

    #[test]
    fn readback_ffi_gpu_path_roundtrips_unaligned_buffer() {
        let gpu = match GpuDevice::new(None) {
            Ok(gpu) => gpu,
            Err(_) => {
                eprintln!("skipping GPU FFI readback test: no adapter available");
                return;
            }
        };
        let mut world = setup_world();
        world.insert_resource(gpu);
        world.insert_resource(BufferStore::new());

        {
            let _guard = WorldPtrTestGuard::new(&mut world);
            let mut buffer_handle = 0_u64;
            let status =
                unsafe { acacia_compute_buffer_create(3, 1, 2, &mut buffer_handle as *mut u64) };
            assert_eq!(status, StatusCode::Ok);

            let source = [4_u8, 5, 6];
            let status = unsafe {
                acacia_compute_buffer_set_data(buffer_handle, source.as_ptr(), source.len() as i32)
            };
            assert_eq!(status, StatusCode::Ok);

            let mut readback_handle = 0_u64;
            let status = unsafe {
                acacia_readback_request_buffer(buffer_handle, &mut readback_handle as *mut u64)
            };
            assert_eq!(status, StatusCode::Ok);
            assert!(world.get_resource::<GpuDevice>().is_some());
            assert!(world.get_resource::<BufferStore>().is_some());

            let mut readback_status = ReadbackStatus::Pending as u8;
            for _ in 0..64 {
                world.resource::<GpuDevice>().poll_wait();
                let status = unsafe { acacia_readback_poll(readback_handle, &mut readback_status) };
                assert_eq!(status, StatusCode::Ok);
                assert!(world.get_resource::<GpuDevice>().is_some());
                assert!(world.get_resource::<BufferStore>().is_some());
                if readback_status != ReadbackStatus::Pending as u8 {
                    break;
                }
                std::thread::yield_now();
            }
            assert_eq!(readback_status, ReadbackStatus::Done as u8);

            let mut output = [0_u8; 3];
            let status = unsafe {
                acacia_readback_get_data(readback_handle, output.as_mut_ptr(), output.len() as i32)
            };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(output, source);
            assert_eq!(acacia_readback_release(readback_handle), StatusCode::Ok);
        }

        let _ = world.remove_resource::<BufferStore>();
        if let Some(gpu) = world.remove_resource::<GpuDevice>() {
            gpu.poll_and_destroy();
        }
    }
}
