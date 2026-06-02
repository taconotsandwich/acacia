use acacia_gpu::TextureHandle;

/// Index into `RenderGraph::resources`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VirtualResourceId(pub(crate) u32);

/// How a texture resource is sized relative to the viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResourceSizing {
    /// Fraction of viewport dimensions. 1.0 = full viewport, 0.5 = half-res.
    ViewportRelative(f32),
    /// Absolute pixel dimensions.
    Fixed { width: u32, height: u32 },
}

/// What kind of resource a virtual resource represents.
#[derive(Debug, Clone)]
pub enum VirtualResourceDesc {
    Texture {
        format: wgpu::TextureFormat,
        sizing: ResourceSizing,
        /// Number of array layers. `1` for an ordinary 2D texture; `> 1` for an
        /// array target (`depth_or_array_layers` on the physical texture, whose
        /// default view is `D2Array`). Used by multiview passes.
        array_layers: u32,
    },
    Buffer {
        usage: wgpu::BufferUsages,
        size: u64,
    },
    ImportedTexture {
        handle: TextureHandle,
    },
}

/// A virtual resource in the render graph. Tracks its description,
/// which pass writes it, and which passes read it.
pub struct VirtualResource {
    pub(crate) name: String,
    pub(crate) desc: VirtualResourceDesc,
    pub(crate) writer: Option<super::pass::PassId>,
    pub(crate) writers: Vec<super::pass::PassId>,
    pub(crate) readers: Vec<super::pass::PassId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_resource_id_equality() {
        let a = VirtualResourceId(0);
        let b = VirtualResourceId(0);
        let c = VirtualResourceId(1);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn virtual_resource_id_hash() {
        use std::collections::HashSet;
        let mut set = HashSet::new();
        set.insert(VirtualResourceId(0));
        set.insert(VirtualResourceId(1));
        set.insert(VirtualResourceId(0));
        assert_eq!(set.len(), 2);
    }

    #[test]
    fn resource_sizing_viewport_relative() {
        let sizing = ResourceSizing::ViewportRelative(0.5);
        match sizing {
            ResourceSizing::ViewportRelative(s) => assert!((s - 0.5).abs() < f32::EPSILON),
            _ => panic!("expected ViewportRelative"),
        }
    }

    #[test]
    fn resource_sizing_fixed() {
        let sizing = ResourceSizing::Fixed {
            width: 2048,
            height: 2048,
        };
        match sizing {
            ResourceSizing::Fixed { width, height } => {
                assert_eq!(width, 2048);
                assert_eq!(height, 2048);
            }
            _ => panic!("expected Fixed"),
        }
    }

    #[test]
    fn virtual_resource_desc_texture() {
        let desc = VirtualResourceDesc::Texture {
            format: wgpu::TextureFormat::Rgba8Unorm,
            sizing: ResourceSizing::ViewportRelative(1.0),
            array_layers: 1,
        };
        match &desc {
            VirtualResourceDesc::Texture { format, .. } => {
                assert_eq!(*format, wgpu::TextureFormat::Rgba8Unorm);
            }
            _ => panic!("expected Texture"),
        }
    }

    #[test]
    fn virtual_resource_desc_buffer() {
        let desc = VirtualResourceDesc::Buffer {
            usage: wgpu::BufferUsages::STORAGE,
            size: 1024,
        };
        match &desc {
            VirtualResourceDesc::Buffer { usage, size } => {
                assert!(usage.contains(wgpu::BufferUsages::STORAGE));
                assert_eq!(*size, 1024);
            }
            _ => panic!("expected Buffer"),
        }
    }

    #[test]
    fn virtual_resource_desc_imported() {
        let desc = VirtualResourceDesc::ImportedTexture {
            handle: TextureHandle::PLACEHOLDER,
        };
        match &desc {
            VirtualResourceDesc::ImportedTexture { handle } => {
                assert_eq!(*handle, TextureHandle::PLACEHOLDER);
            }
            _ => panic!("expected ImportedTexture"),
        }
    }
}
