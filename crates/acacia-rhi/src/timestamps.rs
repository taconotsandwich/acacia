use std::ops::Range;

use crate::{QuerySetDescriptor, QuerySetHandle, QueryType, RhiError, RhiResult, SubmissionId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimestampReadback {
    pub query_set: QuerySetHandle,
    pub range: Range<u32>,
    pub after: SubmissionId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimestampResults {
    pub values: Vec<u64>,
    /// Number of valid counter bits, or `None` when the provider does not expose it.
    pub valid_bits: Option<u32>,
}

impl TimestampReadback {
    #[doc(hidden)]
    pub fn validate(
        &self,
        descriptor: &QuerySetDescriptor,
        latest_submitted: Option<SubmissionId>,
    ) -> RhiResult<()> {
        let reason = if descriptor.ty != QueryType::Timestamp {
            Some("query set must contain timestamps")
        } else if self.range.start >= self.range.end || self.range.end > descriptor.count {
            Some("range must be nonempty and inside the query set")
        } else if latest_submitted.is_none_or(|latest| self.after > latest) {
            Some("the requested submission has not been submitted")
        } else {
            None
        };
        match reason {
            Some(reason) => Err(RhiError::InvalidDescriptor {
                object: "timestamp readback",
                reason: reason.into(),
            }),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "tests/timestamps/mod.rs"]
mod tests;
