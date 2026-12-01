use std::sync::Arc;

use acacia_core::{AssetId, TextureColorSpace};
use acacia_ecs::World;
use acacia_gpu::{GpuDevice, TextureHandle, TextureStore, api::TextureView};
use acacia_image::{ImageFormat, Texture};
use acacia_loader::{AssetServer, Handle};
use acacia_material::upload_image_texture;

#[derive(Default)]
pub(super) struct CloudWeather {
    id: Option<AssetId>,
    pending: Option<Handle<Texture>>,
    image: Option<Arc<Texture>>,
    texture: Option<TextureHandle>,
}

impl CloudWeather {
    pub fn resolve(
        &mut self,
        world: &World,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
        id: AssetId,
    ) -> Option<(TextureHandle, TextureView)> {
        if self.id != Some(id) {
            if let Some(texture) = self.texture.take() {
                let _ = textures.release(texture);
            }
            self.id = Some(id);
            self.pending = None;
            self.image = None;
        }
        let image = if id == AssetId::NIL {
            if self.image.is_some() {
                return self.view(textures);
            }
            Arc::new(Texture {
                width: 1,
                height: 1,
                format: ImageFormat::Rgba8,
                data: vec![255; 4],
                mips: Vec::new(),
            })
        } else {
            if self.pending.is_none() {
                self.pending = Some(world.get_resource::<AssetServer>()?.load::<Texture>(id));
            }
            self.pending.as_ref()?.get()?
        };
        if self
            .image
            .as_ref()
            .is_some_and(|previous| Arc::ptr_eq(previous, &image))
        {
            return self.view(textures);
        }
        if let Some(texture) = self.texture.take() {
            let _ = textures.release(texture);
        }
        self.texture = upload_image_texture(gpu, textures, &image, TextureColorSpace::Linear);
        if self.texture.is_none() {
            tracing::warn!("Cloud weather map is incomplete or unsupported");
        }
        self.image = Some(image);
        self.view(textures)
    }

    fn view(&self, textures: &TextureStore) -> Option<(TextureHandle, TextureView)> {
        let handle = self.texture?;
        Some((handle, textures.view(handle).ok()?.clone()))
    }
}
