use super::*;
use acacia_app::{App, MinimalPlugins};
use acacia_gpu::{RenderTexture, RenderTextureRegistry};
use acacia_loader::AssetServer;
use acacia_render::render_texture_asset::RenderTextureAsset;

#[test]
fn live_camera_asset_edits_resolve_targets_and_preserve_authored_ids() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_render3d::RenderPlugin3D);
    app.add_plugin(acacia_render2d::SpritePlugin);
    let asset = AssetId::from_stable_name("live-camera-target");
    let bytes = acacia_binary::binary_value::encode(&Value::Table(Table::from_iter([
        ("width".into(), Value::Integer(96)),
        ("height".into(), Value::Integer(64)),
        ("format".into(), Value::Integer(0)),
    ])));
    let loaded = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<RenderTextureAsset>(asset, &bytes);
    assert!(loaded.get().is_some());

    for camera in ["Camera2D", "Camera3D"] {
        let entity = app.world.spawn();
        let id = app.world.assign_id(entity);
        let mut node = live_node(id, Table::new());
        for selected in [asset.to_string(), String::new(), asset.to_string()] {
            node.components.insert(
                camera.into(),
                Value::Table(Table::from_iter([(
                    "TargetTexture".into(),
                    Value::String(selected.clone()),
                )])),
            );
            apply_to_live_world(
                &mut app.world,
                &node,
                &LiveNodeEdit::ComponentFields(camera.into()),
            )
            .unwrap();
            let bits = match camera {
                "Camera2D" => {
                    app.world
                        .get_component::<acacia_render2d::Camera2D>(entity)
                        .unwrap()
                        .target_texture
                }
                _ => {
                    app.world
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
                let target: acacia_gpu::Handle<RenderTexture> =
                    unsafe { acacia_gpu::Handle::from_bits(bits) };
                let registry = app.world.resource::<RenderTextureRegistry>();
                let target = registry.get(target).unwrap();
                assert_eq!((target.width, target.height), (96, 64));
            }
            let registry = app.world.resource::<NodeComponentRegistry>();
            let serialize = registry
                .get_by_name(camera)
                .unwrap()
                .serialize_fn
                .as_ref()
                .unwrap();
            let saved = serialize(&app.world, entity).unwrap().unwrap();
            let expected = if selected.is_empty() {
                AssetId::NIL.to_string()
            } else {
                selected
            };
            assert_eq!(saved["TargetTexture"].as_str(), Some(expected.as_str()));
        }
    }
}
