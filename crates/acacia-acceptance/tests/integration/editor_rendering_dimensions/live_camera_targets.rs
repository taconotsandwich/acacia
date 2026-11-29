use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_editor_play::{LiveNodeEdit, PlayModeBackend};
use acacia_editor_runtime::{
    RuntimePlayBackend,
    test_support::{enter_with, two_root_world, write_test_manifest},
};
use acacia_gpu::{RenderTexture, RenderTextureRegistry};
use acacia_loader::AssetServer;
use acacia_node::{NodeComponentRegistry, NodeData, file::SerializedReferenceTable};
use acacia_render::render_texture_asset::RenderTextureAsset;
use uuid::Uuid;

fn live_node(node_id: Uuid, scripts: Table) -> NodeData {
    NodeData {
        id: node_id,
        name: "Live".into(),
        order: 0,
        parent: None,
        dimension: None,
        transform_3d: None,
        transform_2d: None,
        components: Table::new(),
        scripts,
        refs: SerializedReferenceTable::new(),
        instance: None,
        overrides: None,
    }
}

#[test]
fn live_camera_asset_edits_resolve_targets_and_preserve_authored_ids() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), &[], "");
    let mut backend = RuntimePlayBackend::new(&[]);
    enter_with(&mut backend, &two_root_world(), project.path(), |app| {
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        app.add_plugin(acacia_render2d::SpritePlugin);
        Ok(())
    })
    .unwrap();
    let asset = AssetId::from_stable_name("live-camera-target");
    let bytes = acacia_binary::binary_value::encode(&Value::Table(Table::from_iter([
        ("width".into(), Value::Integer(96)),
        ("height".into(), Value::Integer(64)),
        ("format".into(), Value::Integer(0)),
    ])))
    .unwrap();
    let loaded = backend
        .play_session()
        .unwrap()
        .world()
        .resource::<AssetServer>()
        .load_from_bytes::<RenderTextureAsset>(asset, &bytes);
    assert!(loaded.get().is_some());

    for camera in ["Camera2D", "Camera3D"] {
        let world = backend.play_session_mut().unwrap().world_mut();
        let entity = world.spawn();
        let id = world.assign_id(entity);
        let mut node = live_node(id, Table::new());
        for selected in [asset.to_string(), String::new(), asset.to_string()] {
            node.components.insert(
                camera.into(),
                Value::Table(Table::from_iter([(
                    "TargetTexture".into(),
                    Value::String(selected.clone()),
                )])),
            );
            backend
                .apply_node(&node, &LiveNodeEdit::ComponentFields(camera.into()))
                .unwrap();
            let world = backend.play_session().unwrap().world();
            let bits = match camera {
                "Camera2D" => {
                    world
                        .get_component::<acacia_render2d::Camera2D>(entity)
                        .unwrap()
                        .target_texture
                }
                _ => {
                    world
                        .get_component::<acacia_render3d::Camera3D>(entity)
                        .unwrap()
                        .target_texture
                }
            };
            if selected.is_empty() {
                assert_eq!(bits, 0);
            } else {
                assert_ne!(bits, 0);
                // The handle came from this world's render texture registry.
                let target: acacia_gpu::Handle<RenderTexture> = acacia_gpu::Handle::from_bits(bits);
                let registry = world.resource::<RenderTextureRegistry>();
                let target = registry.get(target).unwrap();
                assert_eq!((target.width, target.height), (96, 64));
            }
            let registry = world.resource::<NodeComponentRegistry>();
            let serialize = registry
                .get_by_name(camera)
                .unwrap()
                .serialize_fn
                .as_ref()
                .unwrap();
            let saved = serialize(world, entity).unwrap().unwrap();
            let expected = if selected.is_empty() {
                AssetId::NIL.to_string()
            } else {
                selected
            };
            assert_eq!(saved["TargetTexture"].as_str(), Some(expected.as_str()));
        }
    }
    backend.exit().unwrap();
}
