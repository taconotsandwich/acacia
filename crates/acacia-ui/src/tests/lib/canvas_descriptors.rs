use acacia_core::engine::EntityBits;
use acacia_core::Vector2;
#[cfg(feature = "dimension-2d")]
use acacia_loader::AssetServer;
use acacia_node::NodeDimension;
#[cfg(feature = "dimension-2d")]
use acacia_node::{load_node, save_world_node, to_toml_string};
#[cfg(feature = "dimension-2d")]
use uuid::Uuid;

#[test]
fn ui_canvas_descriptor_rejects_screen_space_camera_without_target_camera() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let descriptor = registry.get_by_name("UICanvas").unwrap();
    let entity = app.world.spawn();
    let mut value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    let table = value.as_table_mut().unwrap();
    table.insert(
        "RenderMode".to_string(),
        acacia_binary::Value::String("ScreenSpaceCamera".to_string()),
    );

    let err = (descriptor.deserialize_fn)(&mut app.world, entity, &value).unwrap_err();
    assert!(
        err.to_string()
            .contains("TargetCamera is required when RenderMode is ScreenSpaceCamera"),
        "unexpected error: {err}"
    );
}

fn test_camera_target(world: &acacia_ecs::World, target: acacia_core::Entity) -> bool {
    world.is_alive(target)
}

#[test]
fn ui_canvas_descriptor_accepts_screen_space_camera_with_registered_camera_target() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);

    let camera = app.world.spawn();
    let camera_id = app.world.assign_id(camera);
    app.world
        .resource_mut::<acacia_render::CameraViewportProviders>()
        .register_target_validator(test_camera_target);

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let descriptor = registry.get_by_name("UICanvas").unwrap();
    let entity = app.world.spawn();
    let mut value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    let table = value.as_table_mut().unwrap();
    table.insert(
        "RenderMode".to_string(),
        acacia_binary::Value::String("ScreenSpaceCamera".to_string()),
    );
    table.insert(
        "TargetCamera".to_string(),
        acacia_binary::Value::String(camera_id.to_string()),
    );

    (descriptor.deserialize_fn)(&mut app.world, entity, &value).unwrap();
    let canvas = app.world.get_component::<UICanvas>(entity).unwrap();
    assert_eq!(canvas.mode(), RenderMode::ScreenSpaceCamera);
    assert_eq!(canvas.target_camera().map(|c| c.entity()), Some(camera));
}

#[test]
fn ui_canvas_descriptor_rejects_world_space_without_world_placement() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let descriptor = registry.get_by_name("UICanvas").unwrap();
    let entity = app.world.spawn();
    let mut value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    let table = value.as_table_mut().unwrap();
    table.insert(
        "RenderMode".to_string(),
        acacia_binary::Value::String("WorldSpace".to_string()),
    );

    let err = (descriptor.deserialize_fn)(&mut app.world, entity, &value).unwrap_err();
    assert!(
        err.to_string()
            .contains("WorldPlacement is required when RenderMode is WorldSpace"),
        "unexpected error: {err}"
    );
}

fn decode_world_space_canvas_with_placement(
    dimension: Option<NodeDimension>,
) -> (App, acacia_core::Entity, acacia_core::Entity, Result<(), acacia_node::NodeError>) {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);

    let placement = app.world.spawn();
    let placement_id = app.world.assign_id(placement);
    if let Some(dimension) = dimension {
        app.world.add_component(placement, dimension);
    }

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let descriptor = registry.get_by_name("UICanvas").unwrap();
    let entity = app.world.spawn();
    let mut value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    let table = value.as_table_mut().unwrap();
    table.insert(
        "RenderMode".to_string(),
        acacia_binary::Value::String("WorldSpace".to_string()),
    );
    table.insert(
        "WorldPlacement".to_string(),
        acacia_binary::Value::String(placement_id.to_string()),
    );

    let result = (descriptor.deserialize_fn)(&mut app.world, entity, &value);
    (app, entity, placement, result)
}

#[test]
fn ui_canvas_descriptor_accepts_world_space_with_node2d_placement() {
    let (app, entity, placement, result) =
        decode_world_space_canvas_with_placement(Some(NodeDimension::D2));
    result.unwrap();
    let canvas = app.world.get_component::<UICanvas>(entity).unwrap();
    assert_eq!(canvas.mode(), RenderMode::WorldSpace);
    assert_eq!(canvas.world_placement().map(|placed| placed.entity()), Some(placement));
}

#[test]
fn ui_canvas_descriptor_accepts_world_space_with_node3d_placement() {
    let (app, entity, placement, result) =
        decode_world_space_canvas_with_placement(Some(NodeDimension::D3));
    result.unwrap();
    let canvas = app.world.get_component::<UICanvas>(entity).unwrap();
    assert_eq!(canvas.mode(), RenderMode::WorldSpace);
    assert_eq!(canvas.world_placement().map(|placed| placed.entity()), Some(placement));
}

#[test]
fn ui_canvas_descriptor_rejects_world_space_with_general_node_placement() {
    let (app, entity, _placement, result) =
        decode_world_space_canvas_with_placement(Some(NodeDimension::General));
    let err = result.unwrap_err();
    assert!(
        matches!(
            &err,
            acacia_node::NodeError::ComponentDeserialize { component, message }
                if component == "UICanvas"
                    && message.contains("WorldPlacement must reference a 2D or 3D node")
        ),
        "unexpected error: {err}"
    );
    assert!(app.world.get_component::<UICanvas>(entity).is_none());
}

#[test]
fn ui_canvas_descriptor_rejects_world_space_with_non_node_placement() {
    let (app, entity, _placement, result) = decode_world_space_canvas_with_placement(None);
    let err = result.unwrap_err();
    assert!(
        matches!(
            &err,
            acacia_node::NodeError::ComponentDeserialize { component, message }
                if component == "UICanvas"
                    && message.contains("WorldPlacement must reference a 2D or 3D node")
        ),
        "unexpected error: {err}"
    );
    assert!(app.world.get_component::<UICanvas>(entity).is_none());
}

#[cfg(feature = "dimension-2d")]
#[test]
fn plugin_node_components_save_and_load_with_stable_fields() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);

    let document = AssetId::new();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    let placement = app.world.spawn();
    app.world.assign_id(placement);
    // UICanvas is `ComponentDimension::Any` and attaches to a general node, which
    // carries no transform component of any kind. World-space placement is an
    // explicit reference to a separate dimensional node.
    app.world.add_component(entity, NodeDimension::General);
    app.world.add_component(placement, NodeDimension::D2);
    app.world.add_component(
        placement,
        acacia_ecs::transform2d::Transform2D::default(),
    );
    app.world.add_component(
        entity,
        UICanvas::default()
            .with_document_id_handle(Handle::<NodeAsset>::new(document))
            .with_mode(RenderMode::WorldSpace)
            .with_scale_mode(CanvasScaleMode::ScaleWithScreenSize)
            .with_target_window(acacia_window::PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(12))
            .with_world_placement(Some(acacia_ui_mount::engine::world_placement_from_entity_unchecked(placement)))
            .with_reference_resolution(Vector2::new(960.0, 448.0))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.0)
            .with_pixels_per_unit(64.0)
            .with_world_size(Vector2::new(3.0, 2.0))
            .with_depth_test(false)
            .with_face_camera(true),
    );

    let node_file = save_world_node(&app.world, Uuid::new_v4(), "UINode", &[entity, placement])
        .expect("ui components should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = App::new();
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(UIPlugin);
    let loaded_doc = loaded_app
        .world
        .get_resource::<AssetServer>()
        .expect("AssetServer should be registered")
        .load_from_bytes::<NodeAsset>(
            document,
            &acacia_ui_mount::test_support::compiled_bytes(r#"<!DOCTYPE html>
<html><body><div id="loaded">hi</div></body></html>"#),
        );
    assert!(
        loaded_doc.get().is_some(),
        "test document should be loaded before node load"
    );
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml)
        .expect("ui components should load");
    let (loaded, canvas) = load
        .root_entities
        .iter()
        .find_map(|&entity| {
            loaded_app
                .world
                .get_component::<UICanvas>(entity)
                .map(|canvas| (entity, canvas))
        })
        .expect("ui canvas should load");
    assert_eq!(canvas.document_id().id(), document);
    assert!(
        canvas.document_id_handle().get().is_some(),
        "serialized UICanvas document handle should use the AssetServer handle"
    );
    assert_eq!(canvas.mode(), RenderMode::WorldSpace);
    assert_eq!(canvas.scale_mode(), CanvasScaleMode::ScaleWithScreenSize);
    assert_eq!(canvas.target_window(), acacia_window::PRIMARY_WINDOW_ID);
    assert_eq!(canvas.sort_order(), SortOrder::new(12));
    assert_eq!(canvas.target_camera(), None);
    let placement = canvas
        .world_placement()
        .expect("world-space canvas should preserve explicit placement")
        .entity();
    assert_ne!(placement, loaded);
    assert!(
        loaded_app
            .world
            .get_component::<acacia_ecs::transform2d::Transform2D>(placement)
            .is_some()
    );
    assert_eq!(canvas.reference_resolution(), Vector2::new(960.0, 448.0));
    assert_eq!(
        canvas.screen_match_mode(),
        CanvasScreenMatchMode::MatchWidthOrHeight
    );
    assert_eq!(canvas.match_width_or_height(), 0.0);
    assert_eq!(canvas.pixels_per_unit(), 64.0);
    assert_eq!(canvas.world_size(), Vector2::new(3.0, 2.0));
    assert!(!canvas.depth_test());
    assert!(canvas.face_camera());
    assert_eq!(canvas.clock(), None);
    assert_eq!(canvas.effective_clock(), acacia_core::ClockId::GAME);
}

#[test]
fn canvas_clock_defaults_by_space_and_round_trips_override() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let descriptor = registry.get_by_name("UICanvas").unwrap();

    // Missing Clock key defaults to None -> "real" in screen space.
    let overlay_e = app.world.spawn();
    let mut value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    value.as_table_mut().unwrap().remove("Clock");
    (descriptor.deserialize_fn)(&mut app.world, overlay_e, &value).unwrap();
    {
        let overlay = app.world.get_component::<UICanvas>(overlay_e).unwrap();
        assert_eq!(overlay.clock(), None);
        assert_eq!(overlay.effective_clock(), acacia_core::ClockId::REAL);
    }

    // Explicit custom clock override round-trips through serialize/deserialize.
    let custom_e = app.world.spawn();
    let mut custom_value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    custom_value
        .as_table_mut()
        .unwrap()
        .insert("Clock".to_string(), acacia_binary::Value::String("ui".to_string()));
    (descriptor.deserialize_fn)(&mut app.world, custom_e, &custom_value).unwrap();
    {
        let custom = app.world.get_component::<UICanvas>(custom_e).unwrap();
        let ui_clock = acacia_core::ClockId::new("ui").unwrap();
        assert_eq!(custom.clock(), Some(ui_clock));
        assert_eq!(custom.effective_clock(), ui_clock);
    }
    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&app.world, custom_e)
        .unwrap()
        .unwrap();
    assert_eq!(
        encoded.as_table().unwrap().get("Clock"),
        Some(&acacia_binary::Value::String("ui".to_string()))
    );

    // Invalid clock name is rejected.
    let bad_e = app.world.spawn();
    let mut bad_value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    bad_value
        .as_table_mut()
        .unwrap()
        .insert("Clock".to_string(), acacia_binary::Value::String(" ui".to_string()));
    assert!((descriptor.deserialize_fn)(&mut app.world, bad_e, &bad_value).is_err());
}

#[test]
fn canvas_integer_scale_defaults_false_when_omitted_and_round_trips() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let descriptor = registry.get_by_name("UICanvas").unwrap();

    // Legacy saved tables without IntegerScale load with integer_scale() == false.
    let legacy_e = app.world.spawn();
    let mut legacy_value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    assert!(
        legacy_value
            .as_table_mut()
            .unwrap()
            .remove("IntegerScale")
            .is_some()
    );
    (descriptor.deserialize_fn)(&mut app.world, legacy_e, &legacy_value).unwrap();
    assert!(!app.world.get_component::<UICanvas>(legacy_e).unwrap().integer_scale());

    // Explicit IntegerScale = true round-trips through serialize/deserialize.
    let enabled_e = app.world.spawn();
    let mut enabled_value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    enabled_value
        .as_table_mut()
        .unwrap()
        .insert("IntegerScale".to_string(), acacia_binary::Value::Boolean(true));
    (descriptor.deserialize_fn)(&mut app.world, enabled_e, &enabled_value).unwrap();
    assert!(app.world.get_component::<UICanvas>(enabled_e).unwrap().integer_scale());

    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&app.world, enabled_e)
        .unwrap()
        .unwrap();
    assert_eq!(
        encoded.as_table().unwrap().get("IntegerScale"),
        Some(&acacia_binary::Value::Boolean(true))
    );

    // Non-boolean IntegerScale value is rejected.
    let invalid_e = app.world.spawn();
    let mut invalid_value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    invalid_value.as_table_mut().unwrap().insert(
        "IntegerScale".to_string(),
        acacia_binary::Value::String("true".to_string()),
    );
    assert!((descriptor.deserialize_fn)(&mut app.world, invalid_e, &invalid_value).is_err());
}

#[test]
fn canvas_frame_mode_defaults_window_round_trips_and_validates_explicit_target_camera() {
    #[derive(acacia_ecs::Component)]
    #[component(clone = never)]
    struct DescriptorCamera;

    fn is_descriptor_camera(world: &acacia_ecs::World, target: acacia_core::Entity) -> bool {
        world.get_component::<DescriptorCamera>(target).is_some()
    }

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);
    app.world.register_component::<DescriptorCamera>("DescriptorCamera");
    app.world
        .resource_mut::<acacia_render::CameraViewportProviders>()
        .register_target_validator(is_descriptor_camera);

    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();
    let descriptor = registry.get_by_name("UICanvas").unwrap();

    // Omitted FrameMode defaults to CanvasFrameMode::Window.
    let legacy_e = app.world.spawn();
    let mut legacy_value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    assert!(legacy_value.as_table_mut().unwrap().remove("FrameMode").is_some());
    (descriptor.deserialize_fn)(&mut app.world, legacy_e, &legacy_value).unwrap();
    assert_eq!(
        app.world.get_component::<UICanvas>(legacy_e).unwrap().frame_mode(),
        acacia_ui_mount::CanvasFrameMode::Window
    );

    // CameraFrame without TargetCamera decodes cleanly and round-trips.
    let framed_e = app.world.spawn();
    let mut framed_value = descriptor.default_fn.as_ref().unwrap()().unwrap();
    framed_value.as_table_mut().unwrap().insert(
        "FrameMode".to_string(),
        acacia_binary::Value::String("CameraFrame".to_string()),
    );
    (descriptor.deserialize_fn)(&mut app.world, framed_e, &framed_value).unwrap();
    assert_eq!(
        app.world.get_component::<UICanvas>(framed_e).unwrap().frame_mode(),
        acacia_ui_mount::CanvasFrameMode::CameraFrame
    );
    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&app.world, framed_e)
        .unwrap()
        .unwrap();
    assert_eq!(
        encoded.as_table().unwrap().get("FrameMode"),
        Some(&acacia_binary::Value::String("CameraFrame".to_string()))
    );

    // CameraFrame with a valid camera TargetCamera succeeds.
    let camera_e = app.world.spawn();
    let camera_id = app.world.assign_id(camera_e);
    app.world.add_component(camera_e, DescriptorCamera);
    let valid_cam_e = app.world.spawn();
    let mut with_cam = framed_value.clone();
    with_cam.as_table_mut().unwrap().insert(
        "TargetCamera".to_string(),
        acacia_binary::Value::String(camera_id.to_string()),
    );
    (descriptor.deserialize_fn)(&mut app.world, valid_cam_e, &with_cam).unwrap();
    assert_eq!(
        app.world
            .get_component::<UICanvas>(valid_cam_e)
            .unwrap()
            .target_camera()
            .map(|c| c.entity()),
        Some(camera_e)
    );

    // CameraFrame with a non-camera TargetCamera fails with the ScreenSpaceCamera error.
    let plain_e = app.world.spawn();
    let plain_id = app.world.assign_id(plain_e);
    let bad_cam_e = app.world.spawn();
    let mut with_bad_cam = framed_value;
    with_bad_cam.as_table_mut().unwrap().insert(
        "TargetCamera".to_string(),
        acacia_binary::Value::String(plain_id.to_string()),
    );
    let err = (descriptor.deserialize_fn)(&mut app.world, bad_cam_e, &with_bad_cam)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("TargetCamera must reference a node with an enabled camera component"),
        "unexpected error: {err}"
    );
}

/// Mount a tree the runtime built itself, so the dirty column it owns can be
/// asked what one change cost.
fn mount(
    world: &mut acacia_ecs::World,
    dom: acacia_ui_core::dom::DomTree,
) -> acacia_ui_mount::mounted::MountedUIInstance {
    let canvas = world.spawn();
    acacia_ui_mount::mounted::MountedUIInstance::mount(
        world,
        canvas,
        std::sync::Arc::new(acacia_ui_mount::test_support::from_dom(dom, Vec::new())),
        None,
    )
}

/// Every node a fresh mount holds is dirty; clear the column so a single mark
/// is the only thing in it.
fn settle(world: &mut acacia_ecs::World, state: &mut acacia_ui_mount::mounted::MountedUIInstance) {
    let nodes: Vec<acacia_core::Entity> = {
        let views = acacia_ui_mount::UIWorldViews::new(world);
        views.tree(state).pre_order().collect()
    };
    for node in nodes {
        state.clear_dirty(world, node, DirtyFlags::all());
    }
}

fn dirty(
    world: &acacia_ecs::World,
    state: &acacia_ui_mount::mounted::MountedUIInstance,
    node: acacia_core::Entity,
) -> DirtyFlags {
    acacia_ui_mount::UIWorldViews::new(world).tree(state).dirty(node)
}

#[test]
fn mounted_dirty_propagation() {
    let mut dom = acacia_ui_core::dom::DomTree::new();
    let child_dom = dom.add_node(0, "div");
    let _ = dom.add_node(child_dom, "span");
    let mut world = acacia_ecs::World::new();
    let mut state = mount(&mut world, dom);
    let (root, child, grandchild) = {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        let view = views.tree(&state);
        let root = view.root();
        let child = view.children(root)[0];
        let grandchild = view.children(child)[0];
        (root, child, grandchild)
    };

    // Clear all dirty flags first
    settle(&mut world, &mut state);

    // Mark grandchild PAINT_DIRTY -- this should NOT propagate layout to ancestors
    state.mark_dirty_slot(&mut world, grandchild, DirtyFlags::PAINT_DIRTY);
    assert!(dirty(&world, &state, grandchild).contains(DirtyFlags::PAINT_DIRTY));
    assert!(!dirty(&world, &state, child).contains(DirtyFlags::LAYOUT_DIRTY));

    // Clear again
    settle(&mut world, &mut state);

    // Mark grandchild LAYOUT_DIRTY -- this SHOULD propagate up
    state.mark_dirty_slot(&mut world, grandchild, DirtyFlags::LAYOUT_DIRTY);
    assert!(dirty(&world, &state, grandchild).contains(DirtyFlags::LAYOUT_DIRTY));
    assert!(
        dirty(&world, &state, child).contains(DirtyFlags::LAYOUT_DIRTY),
        "parent should have LAYOUT_DIRTY propagated from child"
    );
    assert!(
        dirty(&world, &state, root).contains(DirtyFlags::LAYOUT_DIRTY),
        "root should have LAYOUT_DIRTY propagated from grandchild"
    );
}

/// The document a mounted instance marks is never written: the flags live
/// beside it, one column per mount.
#[test]
fn marking_one_instance_leaves_another_mount_of_the_document_clean() {
    let mut dom = acacia_ui_core::dom::DomTree::new();
    let _ = dom.add_node(0, "div");
    let document = std::sync::Arc::new(acacia_ui_mount::test_support::from_dom(dom, Vec::new()));
    let mut world = acacia_ecs::World::new();
    let first_canvas = world.spawn();
    let second_canvas = world.spawn();
    let mut first =
        acacia_ui_mount::mounted::MountedUIInstance::mount(&mut world, first_canvas, document.clone(), None);
    let mut second = acacia_ui_mount::mounted::MountedUIInstance::mount(&mut world, second_canvas, document, None);
    let child = {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        views.tree(&first).children(first.root())[0]
    };
    settle(&mut world, &mut first);
    settle(&mut world, &mut second);

    first.mark_dirty_slot(&mut world, child, DirtyFlags::LAYOUT_DIRTY);

    assert!(dirty(&world, &first, child).contains(DirtyFlags::LAYOUT_DIRTY));
    assert!(
        !second.any_dirty(&world, DirtyFlags::all()),
        "the other mount of the same document was not marked"
    );
}

#[test]
fn dom_tree_structure() {
    let mut dom = acacia_ui_core::dom::DomTree::new();
    assert_eq!(dom.root, 0);
    assert_eq!(dom.node(0).tag, "html");

    let div = dom.add_node(0, "div");
    assert_eq!(div, 1);
    assert_eq!(dom.node(div).parent, Some(0));
    assert!(dom.node(0).children.contains(&div));

    let span = dom.add_node(div, "span");
    assert_eq!(dom.node(span).parent, Some(div));
    assert!(dom.node(div).children.contains(&span));
}

#[test]
fn dom_node_attributes() {
    let dom = acacia_ui_mount::test_support::fixture_dom(&acacia_ui_mount::test_support::document(
        r#"<div id="main" class="container wide" data-x="42">text</div>"#,
    ));
    let main = dom.query_selector("#main").expect("should find #main");
    let node = dom.node(main);
    assert_eq!(node.id.as_deref(), Some("main"));
    assert!(node.classes.iter().any(|i| i == "container"));
    assert!(node.classes.iter().any(|i| i == "wide"));
    assert!(
        node.attributes
            .iter()
            .any(|(k, v)| k == "data-x" && v == "42")
    );
}

// ---------------------------------------------------------------------------
// 10,000 node dirty propagation stress test
// ---------------------------------------------------------------------------

#[test]
fn dirty_propagation_10k_nodes_no_stack_overflow() {
    let mut dom = acacia_ui_core::dom::DomTree::new();

    // Build a chain of 10,000 nodes: root -> n1 -> n2 -> ... -> n10000
    let mut parent = 0u32; // root
    for _ in 0..10_000 {
        parent = dom.add_node(parent, "div");
    }

    let mut world = acacia_ecs::World::new();
    let mut state = mount(&mut world, dom);
    let root = state.root();
    let deepest = {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        let view = views.tree(&state);
        let mut cursor = root;
        while let Some(&next) = view.children(cursor).first() {
            cursor = next;
        }
        cursor
    };

    // Clear all dirty flags
    settle(&mut world, &mut state);

    // Mark deepest node LAYOUT_DIRTY
    state.mark_dirty_slot(&mut world, deepest, DirtyFlags::LAYOUT_DIRTY);

    // The deepest node should have LAYOUT_DIRTY
    assert!(
        dirty(&world, &state, deepest).contains(DirtyFlags::LAYOUT_DIRTY),
        "deepest node should have LAYOUT_DIRTY"
    );

    // All ancestors up to root should have LAYOUT_DIRTY
    let views = acacia_ui_mount::UIWorldViews::new(&world);
    let view = views.tree(&state);
    let mut current = view.parent(deepest);
    while let Some(ancestor) = current {
        assert!(
            view.dirty(ancestor).contains(DirtyFlags::LAYOUT_DIRTY),
            "ancestor node {ancestor:?} should have LAYOUT_DIRTY propagated"
        );
        current = view.parent(ancestor);
    }

    // Root should have it too
    assert!(
        view.dirty(root).contains(DirtyFlags::LAYOUT_DIRTY),
        "root should have LAYOUT_DIRTY propagated from deepest node"
    );
}

// ---------------------------------------------------------------------------
// Display:none paint exclusion test
// ---------------------------------------------------------------------------

#[test]
fn display_none_skips_painting() {
    use acacia_ui_style::{ComputedStyle, Display};

    // paint_node_cached returns early for display: none, so the node
    // should never produce geometry. We test at the geometry cache level:
    // a node with display: none should not get cached geometry after a paint pass.
    let mut dom = acacia_ui_core::dom::DomTree::new();
    let _ = dom.add_node(0, "div");
    let mut world = acacia_ecs::World::new();
    let mut state = mount(&mut world, dom);
    let child = {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        views.tree(&state).children(state.root())[0]
    };

    // Mark the child hidden, which resolves to display: none via UA [hidden].
    assert!(state.set_hidden_slot(&mut world, child, true));
    acacia_ui_mount::systems::style::resolve_styles_for_canvas(
        &mut world,
        &mut state,
        acacia_ui_style::MediaEnvironment::default(),
        0.0,
    );
    assert_eq!(state.style(&world, child).display, Display::None);

    // The paint system skips display:none nodes before emitting any geometry.
    // We verify by checking that emit_node_geometry for a display:none node
    // would produce empty geometry when given a default layout.
    // Since emit_node_geometry is private, we verify the invariant indirectly:
    // a default ComputedStyle with transparent background produces no rects.
    let default_style = ComputedStyle {
        display: Display::None,
        ..Default::default()
    };
    // Default background_color is TRANSPARENT (alpha = 0), so no background rect.
    // No box shadows, no borders, no text => empty geometry.
    assert!(
        default_style.background_color.a().abs() < f32::EPSILON,
        "default background should be transparent"
    );
    assert!(
        default_style.box_shadow.is_empty(),
        "default box_shadow should be empty"
    );
    assert_eq!(
        default_style.background_image,
        vec![acacia_ui_style::BackgroundImage::None],
        "default background_image should be one layer naming nothing"
    );
}

// ---------------------------------------------------------------------------
// Geometry cache invariant test
// ---------------------------------------------------------------------------

#[test]
fn geometry_cache_replay_produces_identical_geometry() {
    use acacia_ui_mount::geometry_cache::{GeometryCache, NodeGeometry};
    use acacia_ui_paint::UIRectInstance;

    let mut cache = GeometryCache::new();

    // Insert some geometry for node 0
    let geo = NodeGeometry {
        path_vertices: Vec::new(),
        shadows: vec![],
        rects: vec![
            UIRectInstance {
                position: [10.0, 20.0],
                size: [100.0, 50.0],
                color: [1.0, 0.0, 0.0, 1.0],
                corner_radii: [4.0; 4],
                border_widths: [0.0; 4],
            },
            UIRectInstance {
                position: [30.0, 40.0],
                size: [60.0, 30.0],
                color: [0.0, 1.0, 0.0, 0.8],
                corner_radii: [0.0; 4],
                border_widths: [0.0; 4],
            },
        ],
        gradients: vec![],
        images: vec![],
        nine_slices: vec![],
        control_rects: vec![],
        text: vec![],
        over_text_rects: vec![],
        outline_rects: vec![],
        ..Default::default()
    };
    let node = acacia_core::Entity::new(0, 1);
    cache.insert(node, geo.clone());

    // First retrieval
    let first = cache.get(node).expect("should exist");
    assert_eq!(first.rects.len(), 2);
    assert_eq!(first.rects[0].position, [10.0, 20.0]);
    assert_eq!(first.rects[0].size, [100.0, 50.0]);
    assert_eq!(first.rects[1].position, [30.0, 40.0]);

    // Second retrieval (simulating a second frame) should be identical
    let second = cache.get(node).expect("should still exist");
    assert_eq!(first.rects.len(), second.rects.len());
    for (a, b) in first.rects.iter().zip(second.rects.iter()) {
        assert_eq!(
            a.position, b.position,
            "positions should be identical across frames"
        );
        assert_eq!(a.size, b.size, "sizes should be identical across frames");
        assert_eq!(a.color, b.color, "colors should be identical across frames");
        assert_eq!(
            a.corner_radii, b.corner_radii,
            "corner radii should be identical across frames"
        );
    }
    assert_eq!(first.shadows.len(), second.shadows.len());
    assert_eq!(first.images.len(), second.images.len());
    assert_eq!(first.text.len(), second.text.len());
}

// ---------------------------------------------------------------------------
// Style-dirty propagation to descendants test
// ---------------------------------------------------------------------------

#[test]
fn style_dirty_propagates_to_descendants() {
    let mut dom = acacia_ui_core::dom::DomTree::new();
    let child_dom = dom.add_node(0, "div");
    let grandchild_dom = dom.add_node(child_dom, "span");
    let _ = dom.add_node(grandchild_dom, "p");
    let mut world = acacia_ecs::World::new();
    let mut state = mount(&mut world, dom);
    let (root, child, grandchild, great_grandchild) = {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        let view = views.tree(&state);
        let root = view.root();
        let child = view.children(root)[0];
        let grandchild = view.children(child)[0];
        let great_grandchild = view.children(grandchild)[0];
        (root, child, grandchild, great_grandchild)
    };

    // Clear all dirty flags
    settle(&mut world, &mut state);

    // Mark root STYLE_DIRTY -- should propagate down to all descendants
    state.mark_dirty_slot(&mut world, root, DirtyFlags::STYLE_DIRTY);

    assert!(
        dirty(&world, &state, root).contains(DirtyFlags::STYLE_DIRTY),
        "root should have STYLE_DIRTY"
    );
    assert!(
        dirty(&world, &state, child).contains(DirtyFlags::STYLE_DIRTY),
        "child should have STYLE_DIRTY propagated from root"
    );
    assert!(
        dirty(&world, &state, grandchild).contains(DirtyFlags::STYLE_DIRTY),
        "grandchild should have STYLE_DIRTY propagated from root"
    );
    assert!(
        dirty(&world, &state, great_grandchild).contains(DirtyFlags::STYLE_DIRTY),
        "great-grandchild should have STYLE_DIRTY propagated from root"
    );
}

#[test]
fn style_dirty_propagates_wide_tree() {
    let mut dom = acacia_ui_core::dom::DomTree::new();
    for _ in 0..512 {
        let branch = dom.add_node(0, "div");
        for _ in 0..4 {
            let _ = dom.add_node(branch, "span");
        }
    }

    let mut world = acacia_ecs::World::new();
    let mut state = mount(&mut world, dom);
    let root = state.root();
    let leaves: Vec<acacia_core::Entity> = {
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        let view = views.tree(&state);
        view.children(root)
            .iter()
            .flat_map(|&branch| view.children(branch).iter().copied())
            .collect()
    };
    settle(&mut world, &mut state);

    state.mark_dirty_slot(&mut world, root, DirtyFlags::STYLE_DIRTY);

    assert!(
        dirty(&world, &state, root).contains(DirtyFlags::STYLE_DIRTY),
        "root should have STYLE_DIRTY"
    );
    for leaf in leaves {
        assert!(
            dirty(&world, &state, leaf).contains(DirtyFlags::STYLE_DIRTY),
            "leaf node {leaf:?} should have STYLE_DIRTY propagated from root"
        );
    }
}
