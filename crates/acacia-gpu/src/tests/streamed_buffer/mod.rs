use super::*;
use crate::api::CommandEncoderDescriptor;
use crate::test_helpers::{gpu_test_graphics_config, try_init_gpu, validate_gpu_test_adapter};
use crate::BackendId;

/// Counters belong to a device, and the shared test device also counts the
/// writes of every test running beside this one.
fn counting_device() -> Option<GpuDevice> {
    try_init_gpu()?;
    let device = GpuDevice::new_with_config(&gpu_test_graphics_config())
        .and_then(validate_gpu_test_adapter)
        .expect("the test adapter opens a second device");
    Some(device)
}

/// A backend that does not track buffer use reports every buffer busy.
fn tracked(gpu: &GpuDevice) -> bool {
    gpu.backend().id != BackendId::WGPU
}

#[test]
fn bytes_a_copy_already_holds_are_not_written_again() {
    let Some(gpu) = try_init_gpu() else { return };
    let streamed = StreamedBuffer::new("streamed", BufferUsages::UNIFORM);
    let mut writes = 0;
    for _ in 0..4 {
        streamed
            .write(&gpu, &[7; 16], |buffer, bytes| {
                writes += 1;
                gpu.write_buffer(buffer, 0, bytes).unwrap();
            })
            .unwrap();
        gpu.poll_wait().unwrap();
    }
    // With buffer use untracked every copy looks busy, so each of the copies
    // is made and written once before the last one is kept.
    assert_eq!(writes, if tracked(&gpu) { 1 } else { COPIES });

    let buffer = streamed
        .write(&gpu, &[9; 40], |buffer, bytes| {
            gpu.write_buffer(buffer, 0, bytes).unwrap();
        })
        .unwrap();
    assert!(buffer.size() >= 40, "{}", buffer.size());
}

#[test]
fn frames_in_flight_write_the_copies_the_gpu_is_done_with_in_place() {
    let Some(gpu) = counting_device() else { return };
    let streamed = StreamedBuffer::new("streamed", BufferUsages::COPY_SRC);
    let sink = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("streamed sink"),
            size: 64,
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        })
        .unwrap();
    let before = gpu.transfer_statistics();
    let frames: u8 = 8;
    for frame in 0..frames {
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("streamed frame"),
        });
        let buffer = streamed
            .write(&gpu, &[frame; 64], |buffer, bytes| {
                encoder.write_buffer(buffer, 0, bytes);
            })
            .unwrap();
        encoder.copy_buffer_to_buffer(&buffer, 0, &sink, 0, 64);
        gpu.submit(encoder.finish()).unwrap();
        // Two frames at a time, so the GPU may still read one while the CPU
        // writes the next.
        if frame % 2 == 1 {
            gpu.poll_wait().unwrap();
        }
    }
    let counted = gpu.transfer_statistics().since(before);
    let read = pollster::block_on(gpu.read_buffer(&sink, 0..64, None)).unwrap();

    assert_eq!(read, [frames - 1; 64]);
    assert_eq!(
        counted.direct_buffer_writes + counted.staged_buffer_writes,
        u64::from(frames),
        "{counted:?}"
    );
    if tracked(&gpu) {
        assert_eq!(counted.staged_buffer_writes, 0, "{counted:?}");
    }
    let copies = streamed.copies.lock().unwrap();
    assert!(copies.as_ref().unwrap().1.iter().count() <= COPIES);
}

#[test]
fn the_uses_of_one_submission_each_write_a_buffer_of_their_own() {
    let Some(gpu) = counting_device() else { return };
    let uses = StreamedBuffers::new("streamed uses", BufferUsages::COPY_SRC);
    let sink = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("streamed uses sink"),
            size: 48,
            usage: BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        })
        .unwrap();
    let before = gpu.transfer_statistics();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("streamed uses"),
    });
    for index in 0..3u8 {
        let buffer = uses
            .get(usize::from(index))
            .write(&gpu, &[index + 1; 16], |buffer, bytes| {
                encoder.write_buffer(buffer, 0, bytes);
            })
            .unwrap();
        encoder.copy_buffer_to_buffer(&buffer, 0, &sink, u64::from(index) * 16, 16);
    }
    gpu.submit(encoder.finish()).unwrap();
    let counted = gpu.transfer_statistics().since(before);
    let read = pollster::block_on(gpu.read_buffer(&sink, 0..48, None)).unwrap();

    let expected: Vec<u8> = (1..=3).flat_map(|byte| [byte; 16]).collect();
    assert_eq!(read, expected);
    if tracked(&gpu) {
        assert_eq!(
            (counted.direct_buffer_writes, counted.staged_buffer_writes),
            (3, 0),
            "{counted:?}"
        );
    }
}

#[test]
fn a_copy_keeps_its_bind_group_until_it_grows() {
    use crate::api::{
        BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
        BindingType, BufferBindingType, ShaderStages,
    };

    let Some(gpu) = counting_device() else { return };
    let layout = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("streamed bound layout"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
        .unwrap();
    let streamed = StreamedBuffer::new("streamed bound", BufferUsages::UNIFORM);
    let mut made = 0;
    let mut bind = |buffer: &Buffer| {
        made += 1;
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("streamed bound group"),
            layout: &layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
    };
    let before = gpu.transfer_statistics();
    for _ in 0..4 {
        streamed.upload_bound(&gpu, &[7; 16], &mut bind).unwrap();
        gpu.poll_wait().unwrap();
    }
    let still = gpu.transfer_statistics().since(before);
    // With buffer use untracked every copy looks busy, so each of the copies
    // is made, written and bound once before the last one is kept.
    let copies = if tracked(&gpu) { 1 } else { COPIES as u64 };
    let writes = |counted: crate::TransferStatistics| {
        counted.direct_buffer_writes + counted.staged_buffer_writes
    };
    assert_eq!(writes(still), copies, "{still:?}");
    if tracked(&gpu) {
        assert_eq!(still.staged_buffer_writes, 0, "{still:?}");
    }

    let before = gpu.transfer_statistics();
    streamed.upload_bound(&gpu, &[9; 64], &mut bind).unwrap();
    let grown = gpu.transfer_statistics().since(before);
    assert_eq!(writes(grown), 1, "{grown:?}");
    assert_eq!(made, copies + 1);
}
