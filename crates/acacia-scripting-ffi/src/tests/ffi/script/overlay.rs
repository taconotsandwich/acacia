use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, ensure_node_runtime};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{DeferredWorldScope, flush_core_commands};
use acacia_scripting_core::{StatusCode, spawn::SpawnOptions};
use uuid::Uuid;

use crate::ffi::entity_ext::{acacia_entity_get_render_layers, acacia_entity_set_render_layers};
use crate::ffi::script::{acacia_script_overlay_begin, acacia_script_overlay_end};
use crate::script_spawn::enqueue_node_file;

#[test]
fn overlay_begin_clears_previous_callback_writes_between_callbacks() {
    let mut world = World::new();
    ensure_node_runtime(&mut world);
    let file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(1),
            name: "Overlay fixture".into(),
            format_version: NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![NodeData::general(Uuid::from_u128(10), "Root")],
    };
    let mut deferred = DeferredWorldScope::enter(&mut world);
    let root = enqueue_node_file(
        deferred.world(),
        AssetId::from_uuid(Uuid::from_u128(100)),
        file,
        SpawnOptions::default(),
    )
    .unwrap();
    let (first_read, second_read, after_end) = enter_world(deferred.world(), |_| {
        acacia_script_overlay_begin();
        assert_eq!(acacia_entity_set_render_layers(root.into(), 0b1010), StatusCode::Ok);
        let first_read = acacia_entity_get_render_layers(root.into());
        acacia_script_overlay_begin();
        let second_read = acacia_entity_get_render_layers(root.into());
        assert_eq!(acacia_entity_set_render_layers(root.into(), 0b0100), StatusCode::Ok);
        acacia_script_overlay_end();
        let after_end = acacia_entity_get_render_layers(root.into());
        (first_read, second_read, after_end)
    })
    .expect("no world is bound");
    deferred.commit();
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert_eq!(first_read, 0b1010);
    assert_eq!(second_read, 1);
    assert_eq!(after_end, 1);
}
