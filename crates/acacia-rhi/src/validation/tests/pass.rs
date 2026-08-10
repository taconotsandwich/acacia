use crate::{
    CommandPacket, ComputeCommand, ComputePassPacket, FrameOperation, GraphicsCapabilities,
    GraphicsFeatures, GraphicsLimits, OrderedSubmission, TransferPacket,
};

use super::test_support::TestResolver;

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
    assert!(frame.validate(&capabilities, &TestResolver::new()).is_err());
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

    let error = submission
        .validate(&capabilities, &TestResolver::new())
        .unwrap_err()
        .to_string();
    assert!(error.contains("operation 1"));
}
