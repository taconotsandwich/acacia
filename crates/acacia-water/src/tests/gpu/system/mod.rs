use super::*;

#[test]
fn surface_layer_mask_defaults_when_render_layers_is_absent_and_reads_component_when_present() {
    let mut world = World::new();
    let default_entity = world.spawn();
    assert_eq!(surface_layer_mask(&world, default_entity), RenderLayers::DEFAULT.0);

    world.register_component::<RenderLayers>("RenderLayers");
    let custom_entity = world.spawn();
    world.add_component(custom_entity, RenderLayers(0b1100));
    assert_eq!(surface_layer_mask(&world, custom_entity), 0b1100);
}
