use super::*;

fn collect_nothing(_world: &World, _output: &mut Vec<RenderDraw2D>) {}

fn submit_nothing(
    _world: &World,
    _pass: &mut RenderPass<'_>,
    _gpu: &GpuDevice,
    _textures: &TextureStore,
    _item_index: usize,
    _target: RenderPassTarget2D,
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
