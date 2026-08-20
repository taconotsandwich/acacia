use acacia_rhi::{
    CommandPacket, ComputeCommand, ComputePassPacket, FrameOperation, OrderedSubmission,
};

use super::validate_submission;

#[test]
fn invalid_submission_reaches_vulkan_when_submit_validation_is_disabled() {
    let submission = OrderedSubmission {
        label: None,
        packets: vec![CommandPacket {
            label: None,
            operations: vec![FrameOperation::Compute(ComputePassPacket {
                label: None,
                timestamp_writes: None,
                commands: vec![ComputeCommand::DispatchWorkgroups([1, 1, 1])],
            })],
        }],
    };

    validate_submission(&submission, || {
        panic!("disabled submit validation requested Vulkan resources")
    })
    .expect("a dispatch without a pipeline passes the disabled submit validator");
}
