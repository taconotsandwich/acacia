use std::sync::Arc;

use acacia_ecs::{Children, Parent, World};

use crate::components::{UIElement, UIText};
use crate::mounted::{MountedUIInstance, UIHandleRefusal};

#[test]
fn mounted_ui_entities_are_parented_under_canvas_and_despawn_on_unmount() {
    let doc = Arc::new(crate::test_support::document(
        r#"<!DOCTYPE html><html><body><div id="box"><span id="lbl">Hi</span></div></body></html>"#,
    ));
    let mut world = World::new();
    let canvas_a = world.spawn();
    let canvas_b = world.spawn();

    let inst_a = MountedUIInstance::mount(&mut world, canvas_a, Arc::clone(&doc), None);
    let inst_b = MountedUIInstance::mount(&mut world, canvas_b, doc, None);

    assert_eq!(world.get::<Parent>(inst_a.root()).map(|p| p.0), Some(canvas_a));
    assert!(
        world
            .get::<Children>(canvas_a)
            .is_some_and(|c| c.0.contains(&inst_a.root()))
    );

    let box_handle = inst_a.element_handle(&world, "box").unwrap();
    let lbl_handle = inst_a.element_handle(&world, "lbl").unwrap();
    let box_entity = inst_a.resolve(&world, box_handle).unwrap();
    let lbl_entity = inst_a.resolve(&world, lbl_handle).unwrap();
    let text_entity = world.get::<Children>(lbl_entity).unwrap().0[0];

    assert!(world.get::<UIElement>(box_entity).is_some());
    assert!(world.get::<UIText>(text_entity).is_some());
    assert_eq!(world.get::<Parent>(lbl_entity).map(|p| p.0), Some(box_entity));
    assert_eq!(world.get::<Parent>(text_entity).map(|p| p.0), Some(lbl_entity));

    // A live entity belonging to another canvas is refused as ForeignInstance.
    assert_eq!(
        inst_b.resolve(&world, box_handle),
        Err(UIHandleRefusal::ForeignInstance)
    );
    assert_eq!(
        inst_b.resolve_entity(&world, box_entity),
        Err(UIHandleRefusal::ForeignInstance)
    );

    // Unmounting canvas A despawns its entire element and text subtree.
    inst_a.unmount(&mut world);
    assert!(!world.is_alive(inst_a.root()));
    assert!(!world.is_alive(box_entity));
    assert!(!world.is_alive(lbl_entity));
    assert!(!world.is_alive(text_entity));
    assert!(world.is_stale_entity(box_entity));
    assert_eq!(inst_a.resolve(&world, box_handle), Err(UIHandleRefusal::Stale));

    // Canvas B's entities remain live and unaffected.
    let b_box = inst_b.element_handle(&world, "box").unwrap();
    assert!(inst_b.resolve(&world, b_box).is_ok());
}
