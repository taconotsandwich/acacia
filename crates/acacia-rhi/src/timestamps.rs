use std::ops::Range;

use crate::{
    DescriptorValidationError, QuerySetDescriptor, QuerySetHandle, QueryType, RhiError, RhiResult, SubmissionId,
};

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
    pub fn validate(&self, descriptor: &QuerySetDescriptor, latest_submitted: Option<SubmissionId>) -> RhiResult<()> {
        let reason = if descriptor.ty != QueryType::Timestamp {
            Some(DescriptorValidationError::QuerySetNotTimestamps { actual: descriptor.ty })
        } else if self.range.start >= self.range.end || self.range.end > descriptor.count {
            Some(DescriptorValidationError::QueryRangeOutOfBounds {
                start: self.range.start,
                end: self.range.end,
                count: descriptor.count,
            })
        } else if latest_submitted.is_none_or(|latest| self.after > latest) {
            Some(DescriptorValidationError::SubmissionNotSubmitted {
                requested: self.after,
                latest: latest_submitted,
            })
        } else {
            None
        };
        match reason {
            Some(reason) => Err(RhiError::InvalidDescriptor {
                object: "timestamp readback",
                reason,
            }),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "tests/timestamps/mod.rs"]
mod tests;
