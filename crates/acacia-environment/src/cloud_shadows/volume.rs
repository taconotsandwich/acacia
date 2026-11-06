use acacia_gpu::{GpuDevice, GpuError, TextureHandle, TextureStore, api::*};

pub(super) struct Volume {
    pub texture: Texture,
    pub view: TextureView,
    pub handle: TextureHandle,
    pub side: u32,
}

impl Volume {
    pub fn new(gpu: &GpuDevice, store: &mut TextureStore, side: u32) -> Result<Self, GpuError> {
        if side > gpu.limits().max_texture_dimension_3d {
            return Err(GpuError::Command(
                "cloud shadow extent exceeds the device limit".into(),
            ));
        }
        let size = Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: side,
        };
        let texture = gpu.create_texture(&TextureDescriptor {
            label: Some("cloud shadow transmission"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D3,
            format: TextureFormat::R32Float,
            usage: TextureUsages::STORAGE_BINDING
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_SRC,
            view_formats: &[],
        })?;
        let handle = store.import_external(&texture, TextureFormat::R32Float, size, 1);
        let view = match store.view(handle) {
            Ok(view) => view.clone(),
            Err(error) => {
                let _ = store.release(handle);
                return Err(error);
            }
        };
        Ok(Self {
            texture,
            view,
            handle,
            side,
        })
    }

    fn owns_handle(&self, store: &TextureStore) -> bool {
        store
            .texture(self.handle)
            .is_ok_and(|texture| texture == &self.texture)
    }

    pub fn retain_in(&mut self, store: &mut TextureStore) {
        if !self.owns_handle(store) {
            self.handle =
                store.import_external(&self.texture, self.texture.format(), self.texture.size(), 1);
        }
    }

    pub fn retire(&self, store: &mut TextureStore) {
        // A recreated store may have reused this numeric handle for another
        // allocation. Only release our exact resource, and never destroy it
        // while previously encoded groups can still retain it.
        if self.owns_handle(store) {
            let _ = store.release(self.handle);
        }
    }
}
