use acacia_app::App;
use acacia_binary::Value;
use acacia_core::{AssetId, Entity, Vector2};
use acacia_node::{NodeAsset, NodeComponentRegistry, NodePlugin};
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_ui_mount::{RenderMode, UICanvas};
use acacia_window::{WindowState, Windows};

fn canvas_app() -> (App, NodeComponentRegistry) {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(crate::UIPlugin);
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    (app, registry)
}

/// Decodes the descriptor's default canvas with `fields` written over it.
fn decode(app: &mut App, registry: &NodeComponentRegistry, fields: &[(&str, Value)]) -> Result<Entity, String> {
    let descriptor = registry.get_by_name("UICanvas").unwrap();
    let mut value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    let table = value.as_table_mut().unwrap();
    for (name, field) in fields {
        table.insert((*name).to_string(), field.clone());
    }
    let entity = app.world.spawn();
    (descriptor.deserialize_fn)(&mut app.world, entity, &value)
        .map(|()| entity)
        .map_err(|error| error.to_string())
}

fn pair(x: f64, y: f64) -> Value {
    Value::Array(vec![Value::Float(x), Value::Float(y)])
}

fn refusal(app: &mut App, registry: &NodeComponentRegistry, fields: &[(&str, Value)]) -> String {
    match decode(app, registry, fields) {
        Ok(entity) => panic!("{fields:?} decoded into {entity:?}"),
        Err(error) => error,
    }
}

#[test]
fn a_canvas_size_needs_two_finite_values_greater_than_zero() {
    let (mut app, registry) = canvas_app();
    for field in ["ReferenceResolution", "WorldSize"] {
        let entity = decode(&mut app, &registry, &[(field, pair(0.25, 0.5))]).unwrap();
        let decoded = {
            let canvas = app.world.get_component::<UICanvas>(entity).unwrap();
            match field {
                "ReferenceResolution" => canvas.reference_resolution(),
                _ => canvas.world_size(),
            }
        };
        assert_eq!(decoded, Vector2::new(0.25, 0.5), "{field}");
        for (x, y) in [
            (0.0, 600.0),
            (800.0, 0.0),
            (-1.0, 600.0),
            (800.0, -1.0),
            (f64::NAN, 600.0),
            (800.0, f64::NAN),
            (f64::INFINITY, 600.0),
            (800.0, f64::INFINITY),
        ] {
            let error = refusal(&mut app, &registry, &[(field, pair(x, y))]);
            assert!(
                error.contains(&format!("{field} must contain finite values greater than zero")),
                "{field} [{x}, {y}]: {error}"
            );
        }
    }
}

#[test]
fn match_width_or_height_is_a_finite_weight_from_zero_to_one() {
    let (mut app, registry) = canvas_app();
    for weight in [0.0, 1.0] {
        let entity = decode(&mut app, &registry, &[("MatchWidthOrHeight", Value::Float(weight))]).unwrap();
        let canvas = app.world.get_component::<UICanvas>(entity).unwrap();
        assert_eq!(f64::from(canvas.match_width_or_height()), weight);
    }
    for weight in [-0.1, 1.1, f64::NAN, f64::INFINITY] {
        let error = refusal(&mut app, &registry, &[("MatchWidthOrHeight", Value::Float(weight))]);
        assert!(
            error.contains("MatchWidthOrHeight must be finite and between 0 and 1"),
            "{weight}: {error}"
        );
    }
}

#[test]
fn pixels_per_unit_is_finite_and_greater_than_zero() {
    let (mut app, registry) = canvas_app();
    let entity = decode(&mut app, &registry, &[("PixelsPerUnit", Value::Float(0.5))]).unwrap();
    assert_eq!(
        app.world.get_component::<UICanvas>(entity).unwrap().pixels_per_unit(),
        0.5
    );
    for ppu in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let error = refusal(&mut app, &registry, &[("PixelsPerUnit", Value::Float(ppu))]);
        assert!(
            error.contains("PixelsPerUnit must be finite and greater than zero"),
            "{ppu}: {error}"
        );
    }
}

#[test]
fn a_target_window_must_be_a_window_the_world_has() {
    let (mut app, registry) = canvas_app();
    let error = refusal(&mut app, &registry, &[("TargetWindow", Value::Integer(7))]);
    assert!(error.contains("TargetWindow does not exist"), "{error}");

    let mut windows = Windows::from_primary(WindowState::default());
    windows
        .states
        .insert(acacia_core::engine::window_id_from_raw(7), WindowState::default());
    app.add_resource(windows);
    let entity = decode(&mut app, &registry, &[("TargetWindow", Value::Integer(7))]).unwrap();
    assert_eq!(
        app.world.get_component::<UICanvas>(entity).unwrap().target_window(),
        acacia_core::engine::window_id_from_raw(7)
    );
    let error = refusal(&mut app, &registry, &[("TargetWindow", Value::Integer(8))]);
    assert!(error.contains("TargetWindow does not exist"), "{error}");
}

#[test]
fn a_world_space_canvas_refuses_a_non_dimensional_placement() {
    let (mut app, registry) = canvas_app();
    let placement = app.world.spawn();
    let placement_id = app.world.assign_id(placement);
    let error = refusal(
        &mut app,
        &registry,
        &[
            ("RenderMode", Value::String("WorldSpace".to_string())),
            ("WorldPlacement", Value::String(placement_id.to_string())),
        ],
    );
    assert!(
        error.contains("WorldPlacement must reference a 2D or 3D node"),
        "{error}"
    );
}

#[test]
fn a_screen_space_camera_canvas_refuses_a_camera_that_is_not_a_ui_target() {
    let (mut app, registry) = canvas_app();
    let camera = app.world.spawn();
    let camera_id = app.world.assign_id(camera);
    let error = refusal(
        &mut app,
        &registry,
        &[
            ("RenderMode", Value::String("ScreenSpaceCamera".to_string())),
            ("TargetCamera", Value::String(camera_id.to_string())),
        ],
    );
    assert!(
        error.contains("TargetCamera must reference a node with an enabled camera component"),
        "{error}"
    );
}

#[test]
fn an_entity_reference_must_resolve_to_a_node_and_blank_means_none() {
    let (mut app, registry) = canvas_app();
    let error = refusal(
        &mut app,
        &registry,
        &[
            ("RenderMode", Value::String("ScreenSpaceCamera".to_string())),
            ("TargetCamera", Value::String(uuid::Uuid::new_v4().to_string())),
        ],
    );
    assert!(error.contains("TargetCamera does not resolve to a node"), "{error}");

    let entity = decode(
        &mut app,
        &registry,
        &[
            ("TargetCamera", Value::String("   ".to_string())),
            ("WorldPlacement", Value::String(String::new())),
        ],
    )
    .unwrap();
    let canvas = app.world.get_component::<UICanvas>(entity).unwrap();
    assert_eq!(canvas.mode(), RenderMode::ScreenSpaceOverlay);
    assert_eq!(canvas.target_camera(), None);
    assert_eq!(canvas.world_placement(), None);
}

/// A canvas and the node it stands on spawn together from one file, under new
/// ids each time.
#[test]
fn a_spawned_world_space_canvas_stands_on_the_node_spawned_with_it() {
    let (mut app, registry) = canvas_app();
    let [root, canvas, placement] = [1, 2, 3].map(uuid::Uuid::from_u128);
    let file = acacia_node::parse_node_file(&format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000009"
name = "Arena"
format_version = {format}

[[node]]
id = "{root}"
name = "Arena"
dimension = "general"

[[node]]
id = "{canvas}"
name = "Canvas"
dimension = "general"
parent = "{root}"

[node.components.UICanvas]
RenderMode = "WorldSpace"
WorldPlacement = "{placement}"

[[node]]
id = "{placement}"
name = "Placement"
dimension = "3d"
parent = "{root}"
"#,
        format = acacia_node::NODE_FILE_FORMAT,
    ))
    .unwrap();

    for _ in 0..2 {
        let spawned =
            acacia_node::instantiate_node_file_with_sources(&mut app.world, &registry, &file, Default::default())
                .unwrap();
        let entity = spawned.source_entities[&canvas];
        let placed_on = app.world.get_component::<UICanvas>(entity).unwrap().world_placement();
        assert_eq!(
            placed_on.map(|placed| placed.entity()),
            Some(spawned.source_entities[&placement])
        );
    }
}

#[test]
fn a_canvas_document_is_the_asset_server_handle_for_its_id() {
    let (mut app, registry) = canvas_app();
    let document = AssetId::new();
    let loaded = app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<NodeAsset>(
            document,
            &acacia_ui_mount::test_support::compiled_bytes("<!DOCTYPE html><html><body><div>hi</div></body></html>"),
        );
    assert!(loaded.get().is_some());
    let entity = decode(
        &mut app,
        &registry,
        &[("Document", Value::String(document.to_string()))],
    )
    .unwrap();
    {
        let canvas = app.world.get_component::<UICanvas>(entity).unwrap();
        assert_eq!(canvas.document_id().id(), document);
        assert!(
            canvas.document_id_handle().get().is_some(),
            "the canvas holds the loaded document"
        );
    }

    let unknown = AssetId::new();
    let entity = decode(&mut app, &registry, &[("Document", Value::String(unknown.to_string()))]).unwrap();
    {
        let canvas = app.world.get_component::<UICanvas>(entity).unwrap();
        assert_eq!(canvas.document_id().id(), unknown);
        assert!(canvas.document_id_handle().get().is_none());
    }

    let entity = decode(&mut app, &registry, &[("Document", Value::String(String::new()))]).unwrap();
    assert_eq!(
        app.world.get_component::<UICanvas>(entity).unwrap().document_id().id(),
        AssetId::NIL
    );
}
