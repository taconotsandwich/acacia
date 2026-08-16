use std::sync::Arc;

use crate::{validation::ValidationResolver, BindGroupEntry, BindGroupHandle, RhiResult};

pub trait SubmissionCatalog: ValidationResolver {
    fn bind_group_entries(&self, h: BindGroupHandle) -> RhiResult<Arc<[BindGroupEntry]>>;
}
