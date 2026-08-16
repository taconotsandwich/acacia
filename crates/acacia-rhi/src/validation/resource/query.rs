use crate::{
    GraphicsCapabilities, GraphicsFeatures, QuerySetDescriptor, QueryType, RhiError, RhiResult,
};

pub fn validate_query_set_descriptor(
    descriptor: &QuerySetDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.count == 0 {
        return Err(RhiError::InvalidDescriptor {
            object: "query set",
            reason: "query count must be nonzero".to_string(),
        });
    }
    if descriptor.ty == QueryType::Timestamp
        && !capabilities
            .features
            .contains(GraphicsFeatures::TIMESTAMP_QUERY)
    {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "TIMESTAMP_QUERY",
        });
    }
    Ok(())
}
