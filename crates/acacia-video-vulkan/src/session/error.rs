use ash::vk;
use thiserror::Error;

/// Failure while creating or driving a Vulkan Video decode session.
#[derive(Debug, Error)]
pub(crate) enum SessionError {
    /// A capability accepted by the general probe cannot serve this stream.
    #[error("Vulkan Video cannot serve this stream: {0}")]
    Unsupported(String),
    /// A Vulkan command returned an error result.
    #[error("{operation} failed with {result:?}")]
    Vulkan {
        /// Vulkan operation whose return value was not successful.
        operation: &'static str,
        /// Error reported by the Vulkan implementation.
        result: vk::Result,
    },
    /// The decoder's cooperative interrupt flag was raised.
    #[error("Vulkan video decode was interrupted")]
    Interrupted,
    /// A submitted decode did not finish within the backend's fixed deadline.
    #[error("Vulkan video decode fence did not signal within {milliseconds} ms")]
    FenceTimeout {
        /// Deadline used for the bounded wait.
        milliseconds: u64,
    },
    /// A packet or parser result cannot be represented by the Vulkan API.
    #[error("invalid Vulkan decode submission: {0}")]
    InvalidSubmission(String),
    /// An AV1 reference name points at a DPB entry which was never populated.
    #[error("AV1 reference name {reference_name} points at unfilled DPB slot {slot}")]
    UnfilledDpbSlot {
        /// AV1 reference-name index, in LAST_FRAME through ALTREF_FRAME order.
        reference_name: usize,
        /// Vulkan DPB slot index selected for that name.
        slot: usize,
    },
    /// Logical AV1 reference-slot lookup failed before Vulkan submission.
    #[error("AV1 DPB reference error: {0}")]
    ReferenceSlot(String),
}

pub(super) fn vk_error(operation: &'static str, result: vk::Result) -> SessionError {
    SessionError::Vulkan { operation, result }
}
