use acacia_ecs::Resource;
use acacia_gpu::{BufferDescriptor, BufferHandle, BufferStore, GpuDevice};
use bytemuck::{Pod, Zeroable};

const DEFAULT_CAPACITY: u32 = 4096;

/// GPU instance data for a single renderable entity.
/// This struct is uploaded to a storage buffer and indexed by `instance_index` in shaders.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InstanceData {
    /// Model matrix (column-major).
    pub model_matrix: [[f32; 4]; 4],
    /// Bounding sphere center in world space.
    pub bounds_center: [f32; 3],
    /// Bounding sphere radius.
    pub bounds_radius: f32,
    /// Mesh ID for vertex/index buffer lookup.
    pub mesh_id: u32,
    /// Material ID for bind group lookup.
    pub material_id: u32,
    /// Entity index for debug/picking.
    pub entity_index: u32,
    /// Currently selected LOD level.
    pub lod_level: u32,
    /// Crossfade factor for LOD transitions (0 = fully visible, 1 = fully discarded).
    pub crossfade_factor: f32,
    /// Padding to align to 16 bytes.
    pub _padding: [f32; 3],
}

// Compile-time assertion: InstanceData must be exactly 112 bytes.
const _: () = assert!(
    std::mem::size_of::<InstanceData>() == 112,
    "InstanceData must be exactly 112 bytes"
);

/// ECS resource managing the GPU instance buffer.
///
/// Each frame, visible entities are packed into this buffer.
/// The GPU culling pass reads it to produce indirect draw arguments.
pub struct InstanceBuffer {
    /// CPU-side staging data.
    data: Vec<InstanceData>,
    /// Maximum number of instances the GPU buffer can hold.
    capacity: u32,
    gpu_buffer: Option<BufferHandle>,
    gpu_capacity_bytes: u64,
    dirty: bool,
}

impl Resource for InstanceBuffer {}

impl InstanceBuffer {
    pub fn new() -> Self {
        Self {
            data: Vec::new(),
            capacity: DEFAULT_CAPACITY,
            gpu_buffer: None,
            gpu_capacity_bytes: 0,
            dirty: false,
        }
    }

    pub fn with_capacity(capacity: u32) -> Self {
        Self {
            data: Vec::with_capacity(capacity as usize),
            capacity,
            gpu_buffer: None,
            gpu_capacity_bytes: 0,
            dirty: false,
        }
    }

    pub fn clear(&mut self) {
        self.data.clear();
        self.dirty = true;
    }

    pub fn push(&mut self, instance: InstanceData) {
        self.data.push(instance);
        self.dirty = true;
    }

    pub fn try_push(&mut self, instance: InstanceData) -> bool {
        if self.data.len() >= self.capacity as usize {
            return false;
        }
        self.data.push(instance);
        self.dirty = true;
        true
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.data)
    }

    pub fn data(&self) -> &[InstanceData] {
        &self.data
    }

    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn gpu_buffer(&self) -> Option<BufferHandle> {
        self.gpu_buffer
    }

    pub fn upload(&mut self, gpu: &GpuDevice, buffers: &mut BufferStore) -> Option<BufferHandle> {
        if self.data.is_empty() {
            return None;
        }

        let required_bytes = self.as_bytes().len() as u64;
        if self.gpu_buffer.is_none() || self.gpu_capacity_bytes < required_bytes {
            if let Some(old) = self.gpu_buffer.take() {
                let _ = buffers.destroy(old);
            }
            self.gpu_buffer = Some(buffers.create(
                gpu,
                &BufferDescriptor {
                    label: "instance_data",
                    size: required_bytes.max(1),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                },
            ));
            self.gpu_capacity_bytes = required_bytes.max(1);
            self.dirty = true;
        }

        let handle = self.gpu_buffer?;
        if self.dirty {
            let bytes = self.as_bytes().to_vec();
            if buffers.write(gpu, handle, 0, &bytes).is_err() {
                return None;
            }
            self.dirty = false;
        }
        Some(handle)
    }
}

impl Default for InstanceBuffer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_data_size() {
        assert_eq!(std::mem::size_of::<InstanceData>(), 112);
    }

    #[test]
    fn instance_data_is_pod() {
        // If this compiles, InstanceData satisfies Pod + Zeroable.
        let _zero: InstanceData = bytemuck::Zeroable::zeroed();
        let bytes: &[u8] = bytemuck::bytes_of(&_zero);
        assert_eq!(bytes.len(), 112);
    }

    #[test]
    fn push_clear_len() {
        let mut buf = InstanceBuffer::new();
        assert!(buf.is_empty());
        assert_eq!(buf.len(), 0);

        buf.push(bytemuck::Zeroable::zeroed());
        assert_eq!(buf.len(), 1);
        assert!(!buf.is_empty());

        buf.push(bytemuck::Zeroable::zeroed());
        assert_eq!(buf.len(), 2);

        buf.clear();
        assert_eq!(buf.len(), 0);
        assert!(buf.is_empty());
    }

    #[test]
    fn as_bytes_returns_correct_count() {
        let mut buf = InstanceBuffer::new();
        assert!(buf.as_bytes().is_empty());

        buf.push(bytemuck::Zeroable::zeroed());
        assert_eq!(buf.as_bytes().len(), 112);

        buf.push(bytemuck::Zeroable::zeroed());
        assert_eq!(buf.as_bytes().len(), 224);
    }

    #[test]
    fn with_capacity_sets_capacity() {
        let buf = InstanceBuffer::with_capacity(8192);
        assert_eq!(buf.capacity(), 8192);
        assert!(buf.is_empty());
    }

    #[test]
    fn try_push_respects_capacity() {
        let mut buf = InstanceBuffer::with_capacity(1);
        assert!(buf.try_push(bytemuck::Zeroable::zeroed()));
        assert!(!buf.try_push(bytemuck::Zeroable::zeroed()));
        assert_eq!(buf.len(), 1);
    }

    #[test]
    fn data_exposes_staged_instances() {
        let mut buf = InstanceBuffer::new();
        let instance = InstanceData {
            entity_index: 42,
            ..bytemuck::Zeroable::zeroed()
        };
        buf.push(instance);

        assert_eq!(buf.data()[0].entity_index, 42);
    }
}
