use std::sync::Arc;

use acacia_gpu::api::{BufferDescriptor, CommandEncoderDescriptor};
use acacia_gpu::{
    BackendRegistry, BufferUsages, GpuDevice, GpuError, GraphicsConfig, StartupBackend,
};

fn open_backend(name: &str) -> Option<GpuDevice> {
    let mut config = GraphicsConfig::default();
    config.selection.startup = StartupBackend::Named(name.to_string());
    match GpuDevice::new_with_config(&config) {
        Ok(gpu) => Some(gpu),
        Err(GpuError::NoAdapter(failure)) => {
            eprintln!("skipping {name} live recording test: {failure}");
            None
        }
        Err(error) => panic!("failed to open linked backend '{name}': {error}"),
    }
}

#[test]
fn linked_backends_preserve_concurrently_recorded_packet_order() {
    let linked = BackendRegistry::with_linked_backends()
        .expect("linked backend registry")
        .linked_backends();
    assert!(
        !linked.is_empty(),
        "test build must link at least one backend"
    );

    for backend in linked {
        let Some(gpu) = open_backend(&backend.name) else {
            continue;
        };
        let gpu = Arc::new(gpu);
        let buffer = Arc::new(
            gpu.create_buffer(&BufferDescriptor {
                label: Some("ordered concurrent recording target"),
                size: 4,
                usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
            .expect("recording target buffer"),
        );

        let command_buffers = std::thread::scope(|scope| {
            let first_gpu = Arc::clone(&gpu);
            let first_buffer = Arc::clone(&buffer);
            let first = scope.spawn(move || {
                let mut encoder = first_gpu.create_command_encoder(&CommandEncoderDescriptor {
                    label: Some("first concurrently recorded packet"),
                });
                encoder.write_buffer(&first_buffer, 0, &[1, 1, 1, 1]);
                encoder.finish()
            });

            let second_gpu = Arc::clone(&gpu);
            let second_buffer = Arc::clone(&buffer);
            let second = scope.spawn(move || {
                let mut encoder = second_gpu.create_command_encoder(&CommandEncoderDescriptor {
                    label: Some("second concurrently recorded packet"),
                });
                encoder.write_buffer(&second_buffer, 0, &[2, 2, 2, 2]);
                encoder.finish()
            });

            vec![first.join().unwrap(), second.join().unwrap()]
        });

        let submission = gpu
            .submit_ordered(command_buffers)
            .expect("ordered packet submission");
        let bytes = pollster::block_on(gpu.read_buffer(&buffer, 0..4, Some(submission)))
            .expect("ordered packet readback");
        assert_eq!(
            bytes,
            [2, 2, 2, 2],
            "{} changed explicit packet order",
            backend.name
        );
    }
}
