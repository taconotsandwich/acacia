use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct BatchKey {
    pub(super) bucket: OpaqueBucket,
    pub(super) pipeline: BatchPipelineSpec,
    pub(super) deformed: bool,
    pub(super) material_bind_group: GpuBindGroupId,
    pub(super) mesh_kind: u8,
    pub(super) vertex_buffer: GpuBufferId,
    pub(super) index_buffer: GpuBufferId,
    pub(super) first_index: u32,
    pub(super) base_vertex: i32,
    pub(super) index_count: u32,
}

impl Ord for BatchKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.bucket
            .cmp(&other.bucket)
            .then_with(|| self.pipeline.cmp(&other.pipeline))
            .then_with(|| self.deformed.cmp(&other.deformed))
            .then_with(|| self.material_bind_group.value().cmp(&other.material_bind_group.value()))
            .then_with(|| self.mesh_kind.cmp(&other.mesh_kind))
            .then_with(|| self.vertex_buffer.value().cmp(&other.vertex_buffer.value()))
            .then_with(|| self.index_buffer.value().cmp(&other.index_buffer.value()))
            .then_with(|| self.first_index.cmp(&other.first_index))
            .then_with(|| self.base_vertex.cmp(&other.base_vertex))
            .then_with(|| self.index_count.cmp(&other.index_count))
    }
}

impl PartialOrd for BatchKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl BatchKey {
    pub(super) fn from_entry(entry: &OpaqueSourceEntry) -> Self {
        Self {
            bucket: entry.bucket,
            pipeline: entry.pipeline.clone(),
            deformed: entry.deformed,
            material_bind_group: entry.material_bind_group,
            mesh_kind: entry.mesh_kind,
            vertex_buffer: entry.vertex_buffer,
            index_buffer: entry.index_buffer,
            first_index: entry.first_index,
            base_vertex: entry.base_vertex,
            index_count: entry.index_count,
        }
    }
}
