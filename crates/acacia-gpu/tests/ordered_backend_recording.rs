use std::sync::Arc;

use acacia_gpu::api::{BufferDescriptor, CommandEncoderDescriptor};
use acacia_gpu::{BufferUsages, GpuDevice, GpuError};

fn open_backend() -> Option<GpuDevice> {
    match GpuDevice::new(None) {
        Ok(gpu) => Some(gpu),
        Err(GpuError::NoAdapter(failure)) => {
            eprintln!("skipping live recording test: {failure}");
            None
        }
        Err(error) => panic!("failed to open linked backend: {error}"),
    }
}

#[test]
fn linked_backend_preserves_concurrently_recorded_packet_order() {
    let Some(gpu) = open_backend() else {
        return;
    };
    let backend_name = gpu.backend().name.clone();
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
        "{backend_name} changed explicit packet order"
    );
}
