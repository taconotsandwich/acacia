use std::sync::Arc;

use acacia_gpu::api::{BufferDescriptor, CommandEncoderDescriptor};
use acacia_gpu::{test_helpers::try_init_gpu, BufferUsages, GpuDevice};

#[test]
fn linked_backend_preserves_concurrently_recorded_packet_order() {
    let Some(gpu) = try_init_gpu().cloned() else {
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

#[test]
fn shared_device_keeps_parallel_submission_dependencies_monotonic() {
    let Some(gpu) = try_init_gpu().cloned() else {
        return;
    };
    let gpu = Arc::new(gpu);
    let submitted = std::thread::scope(|scope| {
        (0..32)
            .map(|index| {
                let gpu = Arc::clone(&gpu);
                scope.spawn(move || submit_marker(&gpu, index))
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|thread| thread.join().expect("submission worker panicked"))
            .collect::<Vec<_>>()
    });

    let expected = submitted
        .into_iter()
        .max()
        .expect("parallel submission set is nonempty");
    let progress = gpu
        .poll_wait()
        .expect("wait for latest parallel submission");
    assert!(progress
        .latest_submitted
        .is_some_and(|latest| latest >= expected));
    assert!(progress
        .latest_completed
        .is_some_and(|latest| latest >= expected));
}

fn submit_marker(gpu: &GpuDevice, index: u32) -> acacia_rhi::SubmissionId {
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("parallel submission marker"),
    });
    let buffer = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("parallel submission target"),
            size: 4,
            usage: BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
        .expect("parallel submission target buffer");
    encoder.write_buffer(&buffer, 0, &index.to_le_bytes());
    gpu.submit(encoder.finish())
        .expect("parallel marker submission")
}
