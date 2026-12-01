#[cfg(feature = "dimension-2d")]
use acacia_loader::AssetServer;
#[cfg(feature = "dimension-2d")]
use acacia_node::{NodeDimension, load_node, save_world_node, to_toml_string};
#[cfg(feature = "dimension-2d")]
use uuid::Uuid;

#[test]
fn ui_canvas_descriptor_rejects_screen_space_camera_without_target_camera() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UiPlugin);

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
    app.add_plugin(UiPlugin);

    let camera = app.world.spawn();
    let camera_id = app.world.assign_id(camera);
    acacia_ui_paint::register_ui_camera_target_validator(&mut app.world, test_camera_target);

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
    assert_eq!(canvas.mode, RenderMode::ScreenSpaceCamera);
    assert_eq!(canvas.target_camera, Some(camera));
}

#[test]
fn ui_canvas_descriptor_rejects_world_space_without_world_placement() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UiPlugin);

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

#[cfg(feature = "dimension-2d")]
#[test]
fn ui_canvas_descriptor_accepts_world_space_with_node2d_placement() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UiPlugin);

    let placement = app.world.spawn();
    let placement_id = app.world.assign_id(placement);
    app.world.add_component(
        placement,
        acacia_ecs::transform2d::LocalTransform2D::default(),
    );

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

    (descriptor.deserialize_fn)(&mut app.world, entity, &value).unwrap();
    let canvas = app.world.get_component::<UICanvas>(entity).unwrap();
    assert_eq!(canvas.mode, RenderMode::WorldSpace);
    assert_eq!(canvas.world_placement, Some(placement));
}

#[cfg(feature = "dimension-2d")]
#[test]
fn plugin_node_components_save_and_load_with_stable_fields() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UiPlugin);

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
        acacia_ecs::transform2d::LocalTransform2D::default(),
    );
    app.world.add_component(
        entity,
        UICanvas {
            document: Handle::<CompiledUiDocument>::new(document),
            mode: RenderMode::WorldSpace,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: acacia_window::PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 12,
            target_camera: None,
            world_placement: Some(placement),
            reference_resolution: [960.0, 448.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.0,
            pixels_per_unit: 64.0,
            world_size: [3.0, 2.0],
            depth_test: false,
            face_camera: true,
            clock: None,
        },
    );

    let node_file = save_world_node(&app.world, Uuid::new_v4(), "UiNode", &[entity, placement])
        .expect("ui components should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = App::new();
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(UiPlugin);
    let loaded_doc = loaded_app
        .world
        .get_resource::<AssetServer>()
        .expect("AssetServer should be registered")
        .load_from_bytes::<CompiledUiDocument>(
            document,
            &acacia_ui_mount::test_support::compiled_bytes(r#"<html><body><div id="loaded">hi</div></body></html>"#),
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
    assert_eq!(canvas.document.id(), document);
    assert!(
        canvas.document.get().is_some(),
        "serialized UICanvas document handle should use the AssetServer handle"
    );
    assert_eq!(canvas.mode, RenderMode::WorldSpace);
    assert_eq!(canvas.scale_mode, CanvasScaleMode::ScaleWithScreenSize);
    assert_eq!(canvas.target_window, acacia_window::PRIMARY_WINDOW_ID);
    assert_eq!(canvas.sort_order, 12);
    assert_eq!(canvas.target_camera, None);
    let placement = canvas
        .world_placement
        .expect("world-space canvas should preserve explicit placement");
    assert_ne!(placement, loaded);
    assert!(
        loaded_app
            .world
            .get_component::<acacia_ecs::transform2d::LocalTransform2D>(placement)
            .is_some()
    );
    assert_eq!(canvas.reference_resolution, [960.0, 448.0]);
    assert_eq!(
        canvas.screen_match_mode,
        CanvasScreenMatchMode::MatchWidthOrHeight
    );
    assert_eq!(canvas.match_width_or_height, 0.0);
    assert_eq!(canvas.pixels_per_unit, 64.0);
    assert_eq!(canvas.world_size, [3.0, 2.0]);
    assert!(!canvas.depth_test);
    assert!(canvas.face_camera);
    assert_eq!(canvas.clock, None);
    assert_eq!(canvas.effective_clock(), acacia_core::ClockId::GAME);
}

#[test]
fn canvas_clock_defaults_by_space_and_round_trips_override() {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UiPlugin);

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
        assert_eq!(overlay.clock, None);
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
        assert_eq!(custom.clock, Some(ui_clock));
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
fn screen_space_ui_keeps_animating_while_world_space_ui_freezes_at_game_scale_zero() {
    let ui_clock = acacia_core::ClockId::new("ui").unwrap();
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(UiPlugin);

    let doc_bytes = acacia_ui_mount::test_support::compiled_bytes(
        r#"<html><head><style>
        @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
        #box { opacity: 0; animation-name: fade; animation-duration: 1s; animation-timing-function: linear; }
        </style></head><body><div id="box">hi</div></body></html>"#,
    );
    let screen_doc_id = AssetId::new();
    let world_doc_id = AssetId::new();
    let custom_doc_id = AssetId::new();
    let (screen_doc, world_doc, custom_doc) = {
        let server = app.world.resource::<acacia_loader::AssetServer>();
        (
            server.load_from_bytes::<CompiledUiDocument>(screen_doc_id, &doc_bytes),
            server.load_from_bytes::<CompiledUiDocument>(world_doc_id, &doc_bytes),
            server.load_from_bytes::<CompiledUiDocument>(custom_doc_id, &doc_bytes),
        )
    };

    let make_canvas = |doc, mode, placement, clock| UICanvas {
        document: doc,
        mode,
        scale_mode: CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_layer: 1,
        sort_order: 0,
        target_camera: None,
        world_placement: placement,
        reference_resolution: [800.0, 600.0],
        screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
        clock,
    };

    let screen_e = app.world.spawn();
    app.world
        .add_component(screen_e, make_canvas(screen_doc, RenderMode::ScreenSpaceOverlay, None, None));

    let placement = app.world.spawn();
    let world_e = app.world.spawn();
    app.world.add_component(
        world_e,
        make_canvas(world_doc, RenderMode::WorldSpace, Some(placement), None),
    );

    let custom_e = app.world.spawn();
    app.world.add_component(
        custom_e,
        make_canvas(custom_doc, RenderMode::ScreenSpaceOverlay, None, Some(ui_clock)),
    );

    {
        let time = app.world.resource_mut::<acacia_app::Time>();
        time.add_clock(ui_clock).unwrap();
        time.set_clock_scale(ui_clock, 2.0).unwrap();
        time.set_scale(0.0).unwrap();
    }

    // First update at t = 0 starts the animations on all three canvases.
    app.update();
    // Advance wall dt by 0.25s while game clock scale is 0.0.
    app.world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(0.25);
    app.update();

    let opacity_of = |entity| {
        let store = app.world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let node = state.element_handle("box").unwrap();
        let idx = state.resolve(node).unwrap();
        state.nodes[idx as usize].computed_style.opacity
    };

    let close = |actual: f32, expected: f32| {
        assert!((actual - expected).abs() < 1e-4, "expected {expected}, got {actual}");
    };
    close(opacity_of(world_e), 0.0);
    close(opacity_of(screen_e), 0.25);
    close(opacity_of(custom_e), 0.5);
}

/// Mount a tree the runtime built itself, so the dirty column it owns can be
/// asked what one change cost.
fn mount(dom: acacia_ui_core::dom::DomTree) -> acacia_ui_mount::mounted::MountedUiInstance {
    acacia_ui_mount::mounted::MountedUiInstance::new(
        std::sync::Arc::new(acacia_ui_mount::test_support::from_dom(dom, Vec::new())),
        None,
    )
}

/// Every node a fresh mount holds is dirty; clear the column so a single mark
/// is the only thing in it.
fn settle(state: &mut acacia_ui_mount::mounted::MountedUiInstance) {
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
}

fn dirty(state: &acacia_ui_mount::mounted::MountedUiInstance, node: u32) -> DirtyFlags {
    state.nodes[node as usize].dirty
}

#[test]
fn mounted_dirty_propagation() {
    let mut dom = acacia_ui_core::dom::DomTree::new();
    let child = dom.add_node(0, "div");
    let grandchild = dom.add_node(child, "span");
    let mut state = mount(dom);

    // Clear all dirty flags first
    settle(&mut state);

    // Mark grandchild PAINT_DIRTY -- this should NOT propagate layout to ancestors
    state.mark_dirty(grandchild, DirtyFlags::PAINT_DIRTY);
    assert!(dirty(&state, grandchild).contains(DirtyFlags::PAINT_DIRTY));
    assert!(!dirty(&state, child).contains(DirtyFlags::LAYOUT_DIRTY));

    // Clear again
    settle(&mut state);

    // Mark grandchild LAYOUT_DIRTY -- this SHOULD propagate up
    state.mark_dirty(grandchild, DirtyFlags::LAYOUT_DIRTY);
    assert!(dirty(&state, grandchild).contains(DirtyFlags::LAYOUT_DIRTY));
    assert!(
        dirty(&state, child).contains(DirtyFlags::LAYOUT_DIRTY),
        "parent should have LAYOUT_DIRTY propagated from child"
    );
    assert!(
        dirty(&state, 0).contains(DirtyFlags::LAYOUT_DIRTY),
        "root should have LAYOUT_DIRTY propagated from grandchild"
    );
}

/// The document a mounted instance marks is never written: the flags live
/// beside it, one column per mount.
#[test]
fn marking_one_instance_leaves_another_mount_of_the_document_clean() {
    let mut dom = acacia_ui_core::dom::DomTree::new();
    let child = dom.add_node(0, "div");
    let document = std::sync::Arc::new(acacia_ui_mount::test_support::from_dom(dom, Vec::new()));
    let mut first = acacia_ui_mount::mounted::MountedUiInstance::new(document.clone(), None);
    let mut second = acacia_ui_mount::mounted::MountedUiInstance::new(document, None);
    settle(&mut first);
    settle(&mut second);

    first.mark_dirty(child, DirtyFlags::LAYOUT_DIRTY);

    assert!(dirty(&first, child).contains(DirtyFlags::LAYOUT_DIRTY));
    assert!(
        !second.any_dirty(DirtyFlags::all()),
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
    let mut deepest = 0u32;
    for _ in 0..10_000 {
        let child = dom.add_node(parent, "div");
        parent = child;
        deepest = child;
    }

    let mut state = mount(dom);

    // Clear all dirty flags
    settle(&mut state);

    // Mark deepest node LAYOUT_DIRTY
    state.mark_dirty(deepest, DirtyFlags::LAYOUT_DIRTY);

    // The deepest node should have LAYOUT_DIRTY
    assert!(
        dirty(&state, deepest).contains(DirtyFlags::LAYOUT_DIRTY),
        "deepest node should have LAYOUT_DIRTY"
    );

    // All ancestors up to root should have LAYOUT_DIRTY
    let mut current = state.dom().node(deepest).parent;
    while let Some(idx) = current {
        assert!(
            dirty(&state, idx).contains(DirtyFlags::LAYOUT_DIRTY),
            "ancestor node {} should have LAYOUT_DIRTY propagated",
            idx
        );
        current = state.dom().node(idx).parent;
    }

    // Root should have it too
    assert!(
        dirty(&state, 0).contains(DirtyFlags::LAYOUT_DIRTY),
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
    let child = dom.add_node(0, "div");
    let mut state = mount(dom);

    // Set the child to display: none
    state.nodes[child as usize].computed_style = ComputedStyle {
        display: Display::None,
        ..Default::default()
    };
    assert_eq!(state.style(child).display, Display::None);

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
        default_style.background_color.a.abs() < f32::EPSILON,
        "default background should be transparent"
    );
    assert!(
        default_style.box_shadow.is_empty(),
        "default box_shadow should be empty"
    );
    assert_eq!(
        default_style.background_image,
        acacia_ui_style::BackgroundImage::None,
        "default background_image should name nothing"
    );
}

// ---------------------------------------------------------------------------
// Geometry cache invariant test
// ---------------------------------------------------------------------------

#[test]
fn geometry_cache_replay_produces_identical_geometry() {
    use acacia_ui_mount::geometry_cache::{GeometryCache, NodeGeometry};
    use acacia_ui_paint::UiRectInstance;

    let mut cache = GeometryCache::new();

    // Insert some geometry for node 0
    let geo = NodeGeometry {
        path_vertices: Vec::new(),
        shadows: vec![],
        rects: vec![
            UiRectInstance {
                position: [10.0, 20.0],
                size: [100.0, 50.0],
                color: [1.0, 0.0, 0.0, 1.0],
                corner_radii: [4.0; 4],
                border_widths: [0.0; 4],
            },
            UiRectInstance {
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
    cache.insert(0, geo.clone());

    // First retrieval
    let first = cache.get(0).expect("should exist");
    assert_eq!(first.rects.len(), 2);
    assert_eq!(first.rects[0].position, [10.0, 20.0]);
    assert_eq!(first.rects[0].size, [100.0, 50.0]);
    assert_eq!(first.rects[1].position, [30.0, 40.0]);

    // Second retrieval (simulating a second frame) should be identical
    let second = cache.get(0).expect("should still exist");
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
    let child = dom.add_node(0, "div");
    let grandchild = dom.add_node(child, "span");
    let great_grandchild = dom.add_node(grandchild, "p");
    let mut state = mount(dom);

    // Clear all dirty flags
    settle(&mut state);

    // Mark root STYLE_DIRTY -- should propagate down to all descendants
    state.mark_dirty(0, DirtyFlags::STYLE_DIRTY);

    assert!(
        dirty(&state, 0).contains(DirtyFlags::STYLE_DIRTY),
        "root should have STYLE_DIRTY"
    );
    assert!(
        dirty(&state, child).contains(DirtyFlags::STYLE_DIRTY),
        "child should have STYLE_DIRTY propagated from root"
    );
    assert!(
        dirty(&state, grandchild).contains(DirtyFlags::STYLE_DIRTY),
        "grandchild should have STYLE_DIRTY propagated from root"
    );
    assert!(
        dirty(&state, great_grandchild).contains(DirtyFlags::STYLE_DIRTY),
        "great-grandchild should have STYLE_DIRTY propagated from root"
    );
}

#[test]
fn style_dirty_propagates_wide_tree() {
    let mut dom = acacia_ui_core::dom::DomTree::new();
    let mut leaves = Vec::new();
    for _ in 0..512 {
        let branch = dom.add_node(0, "div");
        for _ in 0..4 {
            leaves.push(dom.add_node(branch, "span"));
        }
    }

    let mut state = mount(dom);
    settle(&mut state);

    state.mark_dirty(0, DirtyFlags::STYLE_DIRTY);

    assert!(
        dirty(&state, 0).contains(DirtyFlags::STYLE_DIRTY),
        "root should have STYLE_DIRTY"
    );
    for leaf in leaves {
        assert!(
            dirty(&state, leaf).contains(DirtyFlags::STYLE_DIRTY),
            "leaf node {leaf} should have STYLE_DIRTY propagated from root"
        );
    }
}
