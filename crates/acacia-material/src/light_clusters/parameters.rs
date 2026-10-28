use std::sync::{Arc, Mutex, PoisonError};

use acacia_gpu::BufferUsages;
use acacia_render::PersistentBuffer;

use super::LightClusterParamsGpu;

/// One view retains its current immutable parameters. Old graphs hold the
/// previous allocation until their commands finish.
#[derive(Default)]
pub(super) struct ClusterParameters(Mutex<Option<(LightClusterParamsGpu, Arc<PersistentBuffer>)>>);

impl ClusterParameters {
    pub(super) fn buffer(&self, params: LightClusterParamsGpu) -> Arc<PersistentBuffer> {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, buffer)) = slot
            .as_ref()
            .filter(|(value, _)| bytemuck::bytes_of(value) == bytemuck::bytes_of(&params))
        {
            return Arc::clone(buffer);
        }
        let buffer = Arc::new(PersistentBuffer::new(
            "light_cluster_params",
            BufferUsages::STORAGE | BufferUsages::UNIFORM | BufferUsages::COPY_SRC,
            bytemuck::bytes_of(&params).to_vec(),
        ));
        *slot = Some((params, Arc::clone(&buffer)));
        buffer
    }
}
