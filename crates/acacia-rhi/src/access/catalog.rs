use std::sync::Arc;

use crate::{BindGroupEntry, BindGroupHandle, RhiResult, validation::ValidationResolver};

pub trait SubmissionCatalog: ValidationResolver {
    fn bind_group_entries(&self, h: BindGroupHandle) -> RhiResult<Arc<[BindGroupEntry]>>;
}
