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

#[test]
fn collecting_appends_the_worlds_draws_to_existing_output() {
    struct FixtureDraw(RenderDraw2D);
    impl acacia_ecs::Resource for FixtureDraw {}

    fn collect(world: &World, output: &mut Vec<RenderDraw2D>) {
        output.push(world.resource::<FixtureDraw>().0);
    }

    let mut world = World::new();
    let existing = RenderDraw2D::new(3, 4);
    let added = RenderDraw2D::new(17, 9);
    world.insert_resource(FixtureDraw(added));
    let contributor = RenderDrawContributor2D::new("fixture", collect, submit_nothing);
    let mut output = vec![existing];

    contributor.collect(&world, &mut output);

    assert_eq!(output, vec![existing, added]);
}
