//! The cookie textures of the 2D point and spot lights, packed into the
//! shared [`CookieAtlas`], and the binding the 2D light shaders sample them
//! through.

use acacia_core::engine::EntityBits;
use std::collections::HashMap;
use std::sync::OnceLock;

use acacia_core::{Entity, TextureRef};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Active, Resource, World};
use acacia_gpu::api::{Sampler, TexelCopyTextureInfo, Texture, TextureView};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::{COOKIE_ATLAS_IDLE_EVICT_FRAMES, CookieAtlas, CookieAtlasError, CookieAtlasStats, CookieKey};
use acacia_rhi::{
    BindGroupLayoutEntry, BindingType, BufferDataLayout, Extent3d, Origin3d, SamplerBindingType, ShaderStages,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureViewDescriptor, TextureViewDimension,
};

use crate::components::{PointLight2D, SpotLight2D};

/// The cookies of the 2D point and spot lights.
///
/// Each cookie texture takes one slot of the crate's own [`CookieAtlas`],
/// copied when it first appears and again only in a frame its texture
/// changed. `PreRender` resolves the cookies of the active lights, and
/// `prepare_lights_2d` gives each light whose cookie is resident its slot. A
/// cookie that is not loaded yet, does not fit in the atlas or cannot be read
/// draws as no cookie; the last two warn once per light.
pub struct LightCookies2D {
    atlas: CookieAtlas,
    /// What resolving each cookie texture the lights name gave this frame.
    pub(crate) resolved: HashMap<TextureRef, Result<[f32; 4], CookieAtlasError>>,
    /// The active lights with a cookie, kept between frames for its storage.
    requests: Vec<CookieRequest>,
    /// The lights whose cookie could not be drawn in the last frame, and why.
    pub(crate) warned: HashMap<Entity, CookieAtlasError>,
    /// This frame's `warned`, kept between frames for its storage.
    failing: HashMap<Entity, CookieAtlasError>,
    binding: OnceLock<CookieBinding2D>,
}

impl Resource for LightCookies2D {}

impl Default for LightCookies2D {
    fn default() -> Self {
        Self::new()
    }
}

/// An active light with a cookie, ordered by `(index, generation, kind)` of
/// its entity so a full atlas refuses the same lights each frame.
#[derive(Clone, Copy)]
struct CookieRequest {
    order: (u32, u32, u8),
    entity: Entity,
    texture: TextureRef,
}

/// What the passes bind before any cookie is resident, and the sampler they
/// read cookies through.
struct CookieBinding2D {
    _white: Texture,
    white: TextureView,
    sampler: Sampler,
}

impl LightCookies2D {
    pub fn new() -> Self {
        Self::with_atlas(CookieAtlas::new())
    }

    pub(crate) fn with_atlas(atlas: CookieAtlas) -> Self {
        Self {
            atlas,
            resolved: HashMap::new(),
            requests: Vec::new(),
            warned: HashMap::new(),
            failing: HashMap::new(),
            binding: OnceLock::new(),
        }
    }

    /// The bind group layout entries of the cookie atlas and its sampler, at
    /// `texture` and `sampler`, as the 2D light shaders declare them.
    pub fn layout_entries(texture: u32, sampler: u32) -> [BindGroupLayoutEntry; 2] {
        [
            BindGroupLayoutEntry {
                binding: texture,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: sampler,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
        ]
    }

    /// The view and sampler to bind at [`LightCookies2D::layout_entries`]:
    /// the atlas, or a white texel while no cookie is resident.
    pub fn binding(&self, gpu: &GpuDevice) -> Result<(&TextureView, &Sampler), GpuError> {
        let binding = match self.binding.get() {
            Some(binding) => binding,
            None => {
                let built = CookieBinding2D::new(gpu)?;
                self.binding.get_or_init(|| built)
            }
        };
        Ok((self.atlas.view().unwrap_or(&binding.white), &binding.sampler))
    }

    /// The atlas rect `[u_min, v_min, u_size, v_size]` of `texture`, if it
    /// is resident this frame.
    pub(crate) fn uv_rect(&self, texture: TextureRef) -> Option<[f32; 4]> {
        self.resolved.get(&texture).and_then(|outcome| outcome.ok())
    }

    pub(crate) fn atlas_stats(&self) -> CookieAtlasStats {
        self.atlas.stats()
    }

    fn is_clear(&self) -> bool {
        self.resolved.is_empty() && self.warned.is_empty() && self.atlas_stats().resident_count == 0
    }

    fn clear(&mut self) {
        self.resolved.clear();
        self.warned.clear();
        self.atlas.clear_and_release_gpu();
    }

    fn resolve(&mut self, world: &mut World, requests: &[CookieRequest]) {
        self.atlas.begin_frame();
        for request in requests {
            self.atlas.mark_active(CookieKey::Cookie(request.texture));
        }
        // A cookie placed after a repack moved the slots of those resolved
        // before it, so the pass runs once more to give them their new rects.
        let mut repacked = false;
        loop {
            let repacks = self.atlas.stats().repack_count;
            self.resolved.clear();
            for request in requests {
                if !self.resolved.contains_key(&request.texture) {
                    let outcome = self.atlas.resolve_cookie(world, request.texture);
                    self.resolved.insert(request.texture, outcome);
                }
            }
            if repacked || self.atlas.stats().repack_count == repacks {
                break;
            }
            repacked = true;
        }
        self.atlas.evict_idle(COOKIE_ATLAS_IDLE_EVICT_FRAMES);
        self.warn_new_failures(requests);
    }

    /// Warn once for each light whose cookie newly fails to fit or to read.
    fn warn_new_failures(&mut self, requests: &[CookieRequest]) {
        let mut failing = std::mem::take(&mut self.failing);
        failing.clear();
        for request in requests {
            let Some(&Err(error @ (CookieAtlasError::AtlasFull | CookieAtlasError::Unsupported))) =
                self.resolved.get(&request.texture)
            else {
                continue;
            };
            let entity = request.entity;
            if failing.insert(entity, error).is_some() || self.warned.get(&entity) == Some(&error) {
                continue;
            }
            match error {
                CookieAtlasError::AtlasFull => {
                    tracing::warn!(
                        ?entity,
                        "2D light cookie atlas is full; drawing the light without its cookie"
                    );
                }
                _ => tracing::warn!(
                    ?entity,
                    "2D light cookie texture format or sample count is unsupported; drawing the light without its \
                     cookie"
                ),
            }
        }
        self.failing = std::mem::replace(&mut self.warned, failing);
    }
}

impl CookieBinding2D {
    fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        const WHITE_F16: u16 = 0x3C00;
        let size = Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        };
        let white = gpu.create_texture(
            &TextureDescriptor::new(
                size,
                TextureDimension::D2,
                TextureFormat::Rgba16Float,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            )
            .with_label("light2d_cookie_white"),
        )?;
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: &white,
                mip_level: 0,
                origin: Origin3d { x: 0, y: 0, z: 0 },
                aspect: TextureAspect::All,
            },
            bytemuck::bytes_of(&[WHITE_F16; 4]),
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(1),
            },
            size,
        )?;
        let sampler = gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
            label: Some("light2d_cookie_sampler".into()),
            mag_filter: acacia_core::FilterMode::Linear,
            min_filter: acacia_core::FilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            white: white.create_view(&TextureViewDescriptor::default()),
            _white: white,
            sampler,
        })
    }
}

/// Exclusive `PreRender` system: resolve the cookie of every active point and
/// spot light into [`LightCookies2D`], and release the atlas once no light
/// has one.
pub(crate) fn prepare_light_cookies_2d(world: &mut World) {
    let Some(clear) = world.get_resource::<LightCookies2D>().map(|cookies| cookies.is_clear()) else {
        return;
    };
    if !has_cookie_light(world) {
        if !clear {
            world.resource_mut::<LightCookies2D>().clear();
        }
        return;
    }
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    world.resource_scope::<LightCookies2D, _>(|world, mut cookies| {
        let cookies = &mut *cookies;
        let mut requests = std::mem::take(&mut cookies.requests);
        collect_requests(world, &mut requests);
        cookies.resolve(world, &requests);
        cookies.requests = requests;
    });
}

fn has_cookie_light(world: &World) -> bool {
    let mut found = false;
    world.query_each::<(&WorldTransform2D, &PointLight2D), Active, ()>(|(_, light)| {
        found |= !light.cookie().is_nil();
    });
    if !found {
        world.query_each::<(&WorldTransform2D, &SpotLight2D), Active, ()>(|(_, light)| {
            found |= !light.cookie().is_nil();
        });
    }
    found
}

fn collect_requests(world: &World, requests: &mut Vec<CookieRequest>) {
    requests.clear();
    let mut push = |entity: Entity, kind: u8, texture: TextureRef| {
        if !texture.is_nil() {
            requests.push(CookieRequest {
                order: (entity.index(), entity.generation(), kind),
                entity,
                texture,
            });
        }
    };
    world.query_each::<(Entity, &WorldTransform2D, &PointLight2D), Active, ()>(|(entity, _, light)| {
        push(entity, 0, light.cookie());
    });
    world.query_each::<(Entity, &WorldTransform2D, &SpotLight2D), Active, ()>(|(entity, _, light)| {
        push(entity, 1, light.cookie());
    });
    requests.sort_unstable_by_key(|request| request.order);
}

#[cfg(test)]
#[path = "tests/cookies/mod.rs"]
mod tests;
