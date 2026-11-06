use std::sync::{Arc, atomic::Ordering};

use acacia_rhi::{
    BufferDescriptor, BufferHandle, BufferReadback, BufferUsages, CommandPacket, FrameOperation,
    MemoryIntent, ObjectHandle, OrderedSubmission, PollMode, RhiDevice, RhiError, SubmissionId,
    TransferCommand, TransferPacket,
};

use crate::device::WgpuDevice;

use super::block_on;

pub(super) fn qualify(device: &Arc<dyn RhiDevice>) {
    let native = device.as_any().downcast_ref::<WgpuDevice>().unwrap();
    let mut retained = Vec::new();
    let mut last_submission = None;
    for sequence in 0..16u32 {
        let expected: Vec<u8> = [0x51a6_0001, sequence, !sequence, 0x51a6_0002]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        let source = create_buffer(device, BufferUsages::COPY_SRC | BufferUsages::COPY_DST);
        let staging = create_buffer(device, BufferUsages::MAP_READ | BufferUsages::COPY_DST);
        let submission = device
            .submit(OrderedSubmission {
                label: Some("readback retirement copy".into()),
                packets: vec![CommandPacket {
                    label: None,
                    operations: vec![FrameOperation::Transfer(TransferPacket {
                        label: None,
                        commands: vec![
                            TransferCommand::WriteBuffer {
                                buffer: source,
                                offset: 0,
                                data: expected.clone().into(),
                            },
                            TransferCommand::CopyBufferToBuffer {
                                source,
                                source_offset: 0,
                                destination: staging,
                                destination_offset: 0,
                                size: 16,
                            },
                        ],
                    })],
                }],
            })
            .expect("submit the actual guarded copy");
        // The submitted commands retain the native source until completion.
        // No subsequent submit or native poll has driven this callback yet.
        assert!(native.completed_submission.load(Ordering::Acquire) < submission.get());
        device.destroy(ObjectHandle::Buffer(source)).unwrap();
        assert!(native.buffers.lock().get(source).is_err());
        assert!(has_pending_source(native, submission));

        let request = BufferReadback {
            buffer: staging,
            range: 0..16,
            after: submission,
        };
        if sequence == 0 {
            qualify_cancel_and_error(device, native, &request);
            assert!(has_pending_source(native, submission));
        }
        let bytes = block_on(device.read_buffer(request.clone())).expect("map submitted copy");
        assert_eq!(
            bytes, expected,
            "the source survives until its GPU copy completes"
        );
        assert_eq!(
            native.completed_submission.load(Ordering::Acquire),
            submission.get()
        );
        assert!(native.active_readbacks.lock().is_empty());

        // Remapping after the completion callback must work even when its native
        // submission index has already been retired by the first readback.
        assert_eq!(block_on(device.read_buffer(request)).unwrap(), expected);
        device.destroy(ObjectHandle::Buffer(staging)).unwrap();
        retained.push((
            native.submissions.lock().native_indices.len(),
            native.deferred.lock().len(),
        ));
        last_submission = Some(submission);
    }
    assert!(
        retained.iter().all(|entry| *entry == (0, 0)),
        "16 byte-verified readbacks and completion callbacks retained (indices, objects): {retained:?}"
    );
    let last_submission = last_submission.unwrap();
    assert_eq!(
        device
            .poll(PollMode::WaitFor(last_submission))
            .unwrap()
            .latest_completed,
        Some(last_submission),
        "an already completed submission remains waitable after retirement"
    );
}

fn create_buffer(device: &Arc<dyn RhiDevice>, usage: BufferUsages) -> BufferHandle {
    device
        .create_buffer(&BufferDescriptor {
            label: Some("readback retirement data".into()),
            size: 16,
            usage,
            memory: if usage.contains(BufferUsages::MAP_READ) {
                MemoryIntent::CpuReadback
            } else {
                MemoryIntent::GpuOnly
            },
        })
        .unwrap()
}

fn has_pending_source(device: &WgpuDevice, submission: SubmissionId) -> bool {
    device
        .deferred
        .lock()
        .iter()
        .any(|object| object.retire_after == Some(submission))
}

fn qualify_cancel_and_error(
    device: &Arc<dyn RhiDevice>,
    native: &WgpuDevice,
    request: &BufferReadback,
) {
    let canceled = device.map_buffer(request.clone(), Box::new(|_| panic!("unpolled visitor")));
    assert!(
        native
            .active_readbacks
            .lock()
            .contains(&request.buffer.to_bits())
    );
    let duplicate = block_on(device.map_buffer(
        request.clone(),
        Box::new(|_| panic!("a duplicate reservation must not map")),
    ));
    assert!(matches!(duplicate, Err(RhiError::InvalidDescriptor { .. })));
    assert!(
        native
            .active_readbacks
            .lock()
            .contains(&request.buffer.to_bits())
    );
    drop(canceled);
    assert!(native.active_readbacks.lock().is_empty());
    assert!(native.completed_submission.load(Ordering::Acquire) < request.after.get());

    let mut invalid = request.clone();
    invalid.range.start = 1;
    let invalid = block_on(device.map_buffer(invalid, Box::new(|_| panic!("invalid range"))));
    assert!(matches!(invalid, Err(RhiError::InvalidDescriptor { .. })));
    assert!(native.active_readbacks.lock().is_empty());
}
