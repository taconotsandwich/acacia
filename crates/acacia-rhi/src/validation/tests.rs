use crate::{
    BufferHandle, CommandPacket, ComputeCommand, ComputePassPacket, FrameOperation,
    GraphicsCapabilities, GraphicsFeatures, GraphicsLimits, OrderedSubmission, TransferCommand,
    TransferPacket,
};

#[test]
fn dispatch_requires_a_pipeline() {
    let frame = CommandPacket {
        label: None,
        operations: vec![FrameOperation::Compute(ComputePassPacket {
            label: None,
            timestamp_writes: None,
            commands: vec![ComputeCommand::DispatchWorkgroups([1, 1, 1])],
        })],
    };
    let capabilities = GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: crate::Fact::unavailable(),
    };
    assert!(frame.validate(&capabilities).is_err());
}

#[test]
fn buffer_uploads_require_portable_copy_alignment() {
    let buffer = BufferHandle::from_parts(1, 1).unwrap();
    let frame = CommandPacket {
        label: None,
        operations: vec![FrameOperation::Transfer(TransferPacket {
            label: None,
            commands: vec![TransferCommand::WriteBuffer {
                buffer,
                offset: 2,
                data: vec![0; 4],
            }],
        })],
    };
    let capabilities = GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: crate::Fact::unavailable(),
    };

    let error = frame.validate(&capabilities).unwrap_err().to_string();
    assert!(error.contains("buffer write offset"));
}

#[test]
fn ordered_submission_keeps_packet_boundaries_and_global_operation_indices() {
    let submission = OrderedSubmission {
        label: Some("ordered".to_string()),
        packets: vec![
            CommandPacket {
                label: Some("first".to_string()),
                operations: vec![FrameOperation::Transfer(TransferPacket {
                    label: None,
                    commands: Vec::new(),
                })],
            },
            CommandPacket {
                label: Some("second".to_string()),
                operations: vec![FrameOperation::Compute(ComputePassPacket {
                    label: None,
                    timestamp_writes: None,
                    commands: vec![ComputeCommand::DispatchWorkgroups([1, 1, 1])],
                })],
            },
        ],
    };
    let capabilities = GraphicsCapabilities {
        features: GraphicsFeatures::empty(),
        limits: GraphicsLimits::default(),
        formats: Vec::new(),
        timestamp_period_picoseconds: crate::Fact::unavailable(),
    };

    let error = submission.validate(&capabilities).unwrap_err().to_string();
    assert!(error.contains("operation 1"));
}
