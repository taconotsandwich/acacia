use acacia_ecs::World;
use acacia_gpu::api::RenderPass;
use acacia_gpu::{GpuDevice, TextureStore};

/// One draw submitted by a package that extends the shared 2D painter stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderDraw2D {
    pub sort_key: u64,
    pub item_index: usize,
}

impl RenderDraw2D {
    pub const fn new(sort_key: u64, item_index: usize) -> Self {
        Self {
            sort_key,
            item_index,
        }
    }
}

pub type CollectRenderDraws2D = fn(&World, &mut Vec<RenderDraw2D>);
pub type SubmitRenderDraw2D =
    for<'pass> fn(&World, &mut RenderPass<'pass>, &GpuDevice, &TextureStore, usize, bool);

/// Static callbacks through which an optional engine package contributes
/// painter-ordered draws to the single `acacia::render2d` pass.
#[derive(Clone, Copy)]
pub struct RenderDrawContributor2D {
    id: &'static str,
    collect: CollectRenderDraws2D,
    submit: SubmitRenderDraw2D,
}

impl RenderDrawContributor2D {
    pub const fn new(
        id: &'static str,
        collect: CollectRenderDraws2D,
        submit: SubmitRenderDraw2D,
    ) -> Self {
        Self {
            id,
            collect,
            submit,
        }
    }

    pub const fn id(&self) -> &'static str {
        self.id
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
        lit: bool,
    ) {
        (self.submit)(world, pass, gpu, textures, item_index, lit);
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
        self.contributors
            .iter()
            .any(|contributor| contributor.id == id)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &RenderDrawContributor2D> {
        self.contributors.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_nothing(_world: &World, _output: &mut Vec<RenderDraw2D>) {}

    fn submit_nothing(
        _world: &World,
        _pass: &mut RenderPass<'_>,
        _gpu: &GpuDevice,
        _textures: &TextureStore,
        _item_index: usize,
        _lit: bool,
    ) {
    }

    #[test]
    fn registering_the_same_id_replaces_instead_of_duplicating() {
        let mut registry = RenderDrawRegistry2D::new();
        let contributor = RenderDrawContributor2D::new("test", collect_nothing, submit_nothing);
        registry.register(contributor);
        registry.register(contributor);

        assert!(registry.contains("test"));
        assert_eq!(registry.iter().count(), 1);
    }
}
