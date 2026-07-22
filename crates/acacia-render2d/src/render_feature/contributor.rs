use acacia_ecs::World;
use acacia_gpu::api::RenderPass;
use acacia_gpu::{GpuDevice, TextureStore};

/// One draw submitted by a package that extends the shared 2D painter stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Render2DDraw {
    pub sort_key: u64,
    pub item_index: usize,
}

impl Render2DDraw {
    pub const fn new(sort_key: u64, item_index: usize) -> Self {
        Self {
            sort_key,
            item_index,
        }
    }
}

pub type CollectRender2DDraws = fn(&World, &mut Vec<Render2DDraw>);
pub type SubmitRender2DDraw =
    for<'pass> fn(&World, &mut RenderPass<'pass>, &GpuDevice, &TextureStore, usize, bool);

/// Static callbacks through which an optional engine package contributes
/// painter-ordered draws to the single `acacia::render2d` pass.
#[derive(Clone, Copy)]
pub struct Render2DDrawContributor {
    id: &'static str,
    collect: CollectRender2DDraws,
    submit: SubmitRender2DDraw,
}

impl Render2DDrawContributor {
    pub const fn new(
        id: &'static str,
        collect: CollectRender2DDraws,
        submit: SubmitRender2DDraw,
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

    pub(crate) fn collect(&self, world: &World, output: &mut Vec<Render2DDraw>) {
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
pub struct Render2DDrawRegistry {
    contributors: Vec<Render2DDrawContributor>,
}

impl acacia_ecs::Resource for Render2DDrawRegistry {}

impl Render2DDrawRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, contributor: Render2DDrawContributor) {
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

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Render2DDrawContributor> {
        self.contributors.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_nothing(_world: &World, _output: &mut Vec<Render2DDraw>) {}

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
        let mut registry = Render2DDrawRegistry::new();
        let contributor = Render2DDrawContributor::new("test", collect_nothing, submit_nothing);
        registry.register(contributor);
        registry.register(contributor);

        assert!(registry.contains("test"));
        assert_eq!(registry.iter().count(), 1);
    }
}
