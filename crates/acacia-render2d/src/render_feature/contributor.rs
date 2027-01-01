use acacia_core::Entity;
use acacia_ecs::World;
use acacia_gpu::api::RenderPass;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_rhi::TextureFormat;

use crate::camera_selection::RenderCamera2D;
use crate::pipeline::SpriteTargetSpace;
use crate::sprite_mask::SpriteMaskInteraction;

/// One draw submitted by a package that extends the shared 2D painter stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderDraw2D {
    pub sort_key: u128,
    pub item_index: usize,
    pub mask_interaction: SpriteMaskInteraction,
    /// The entity the draw belongs to, whose `SortingGroup` it sorts in. A draw
    /// without one sorts by `sort_key` alone.
    pub entity: Option<Entity>,
}

impl RenderDraw2D {
    pub const fn new(sort_key: u128, item_index: usize) -> Self {
        Self {
            sort_key,
            item_index,
            mask_interaction: SpriteMaskInteraction::None,
            entity: None,
        }
    }

    pub const fn with_entity(mut self, entity: Entity) -> Self {
        self.entity = Some(entity);
        self
    }

    pub const fn with_mask_interaction(mut self, mask_interaction: SpriteMaskInteraction) -> Self {
        self.mask_interaction = mask_interaction;
        self
    }
}

/// The colour target of the pass a contributed draw is submitted into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RenderPassTarget2D {
    /// The format the draw's pipeline must write, which differs from the
    /// frame target's when the camera renders into a target texture.
    pub color_format: TextureFormat,
    /// The target's sample count, which the draw's pipeline must match.
    pub sample_count: u32,
    /// The light the target holds, which the draw must write.
    pub space: SpriteTargetSpace,
    /// The pass also writes the sprite normal target 2D lighting reads.
    pub lit: bool,
    /// Depth-stencil attachment format when the sprite pass activates stencil
    /// masking (`None` when stencil is inactive).
    pub stencil_format: Option<TextureFormat>,
    /// Stencil test requested by the contributed [`RenderDraw2D`].
    pub mask_interaction: SpriteMaskInteraction,
}

pub type CollectRenderDraws2D = fn(&World, &mut Vec<RenderDraw2D>);
pub type SubmitRenderDraw2D =
    for<'pass> fn(&World, &mut RenderPass<'pass>, &GpuDevice, &TextureStore, usize, RenderPassTarget2D);
/// Re-prepares a contributor's draws for one camera's render job, when a frame
/// renders more than one `Camera2D`.
pub type PrepareRenderDraws2D = fn(&mut World, &RenderCamera2D);

/// Static callbacks through which an optional engine package contributes
/// painter-ordered draws to the single `acacia::sprites` pass.
#[derive(Clone, Copy)]
pub struct RenderDrawContributor2D {
    id: &'static str,
    collect: CollectRenderDraws2D,
    submit: SubmitRenderDraw2D,
    prepare: Option<PrepareRenderDraws2D>,
}

impl RenderDrawContributor2D {
    pub const fn new(id: &'static str, collect: CollectRenderDraws2D, submit: SubmitRenderDraw2D) -> Self {
        Self {
            id,
            collect,
            submit,
            prepare: None,
        }
    }

    /// Prepare this contributor's draws again for each camera job, so a camera
    /// other than the active one draws what it sees.
    pub const fn with_prepare(self, prepare: PrepareRenderDraws2D) -> Self {
        Self {
            prepare: Some(prepare),
            ..self
        }
    }

    pub const fn id(&self) -> &'static str {
        self.id
    }

    pub(crate) fn prepare(&self) -> Option<PrepareRenderDraws2D> {
        self.prepare
    }

    pub(crate) fn collect(&self, world: &World, output: &mut Vec<RenderDraw2D>) {
        (self.collect)(world, output);
    }

    pub(crate) fn submit(
        &self,
        world: &World,
        pass: &mut RenderPass<'_>,
        gpu: &GpuDevice,
        textures: &TextureStore,
        item_index: usize,
        target: RenderPassTarget2D,
    ) {
        (self.submit)(world, pass, gpu, textures, item_index, target);
    }
}

/// Startup-built registry of optional draw contributors. It changes package
/// ownership without creating a second render feature or render pass.
#[derive(Default)]
pub struct RenderDrawRegistry2D {
    contributors: Vec<RenderDrawContributor2D>,
}

impl acacia_ecs::Resource for RenderDrawRegistry2D {}

impl RenderDrawRegistry2D {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, contributor: RenderDrawContributor2D) {
        if let Some(existing) = self
            .contributors
            .iter_mut()
            .find(|existing| existing.id == contributor.id)
        {
            *existing = contributor;
        } else {
            self.contributors.push(contributor);
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.contributors.iter().any(|contributor| contributor.id == id)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &RenderDrawContributor2D> {
        self.contributors.iter()
    }
}

#[cfg(test)]
#[path = "../tests/render_feature/contributor/mod.rs"]
mod tests;
