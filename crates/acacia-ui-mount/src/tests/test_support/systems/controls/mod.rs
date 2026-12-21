use super::*;
use acacia_ui_core::dom::DomTree;
use std::sync::Arc;

/// Mount a document holding one control, so the readers can be asked what that
/// control says. Returns `(world, instance, control_entity)`.
pub fn mounted(tag: &str, attributes: &[(&str, &str)]) -> (World, MountedUIInstance, acacia_core::Entity) {
    let mut dom = DomTree::new();
    let control = dom.add_node(dom.root, tag);
    for (name, value) in attributes {
        dom.nodes[control as usize]
            .attributes
            .push(((*name).to_owned(), (*value).to_owned()));
    }
    let mut world = World::new();
    let canvas = world.spawn();
    let state = MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(crate::test_support::from_dom(dom, Vec::new())),
        None,
    );
    let control_entity = world.get::<acacia_ecs::Children>(state.root()).unwrap().0[0];
    (world, state, control_entity)
}
