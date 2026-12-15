// -----------------------------------------------------------------------
// A canvas that keeps a constant physical size: a CSS pixel is 1/96 inch
// on the monitor the window is on, read from the density it reports.
// -----------------------------------------------------------------------

/// Mount one overlay canvas that keeps its physical size on a 1920x1080
/// window at scale 2, which is 960x540 logical pixels.
fn world_with_physical_size_canvas() -> (acacia_ecs::World, acacia_core::Entity) {
    let mut world = acacia_ecs::World::new();
    world.register_event::<AssetEvent>();
    world.register_component::<UICanvas>("UICanvas");
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(WindowState {
        width: 1920,
        height: 1080,
        scale_factor: 2.0,
        ..WindowState::default()
    });
    let handle = loaded_document_handle(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let entity = world.spawn();
    world.add_component(
        entity,
        UICanvas {
            scale_mode: CanvasScaleMode::ConstantPhysicalSize,
            ..overlay_canvas(handle)
        },
    );
    (world, entity)
}

fn layout_at_density(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    pixels_per_inch: Option<f32>,
) -> Option<[f32; 2]> {
    world.resource_mut::<WindowState>().pixels_per_inch = pixels_per_inch;
    ui_canvas_sync_system(world);
    ui_layout_system(world);
    let store = world.resource::<UIDocumentStore>();
    store
        .get(entity)
        .expect("canvas should be mounted")
        .last_layout_size
}

#[test]
fn constant_physical_size_lays_out_in_inches_of_the_monitor_it_is_on() {
    let (mut world, entity) = world_with_physical_size_canvas();

    // 288 pixels per inch at scale 2 is 144 logical pixels per inch: 1.5
    // logical pixels for each 1/96 inch.
    assert_eq!(
        layout_at_density(&mut world, entity, Some(288.0)),
        Some([640.0, 360.0])
    );
    // Moving to a sparser monitor at the same scale lays out again, with
    // more CSS pixels across the same window.
    assert_eq!(
        layout_at_density(&mut world, entity, Some(144.0)),
        Some([1280.0, 720.0])
    );
    // 192 pixels per inch at scale 2 is the density CSS assumes.
    assert_eq!(
        layout_at_density(&mut world, entity, Some(192.0)),
        Some([960.0, 540.0])
    );
}

#[test]
fn constant_physical_size_without_a_density_keeps_logical_pixels() {
    let (mut world, entity) = world_with_physical_size_canvas();

    assert_eq!(
        layout_at_density(&mut world, entity, Some(288.0)),
        Some([640.0, 360.0])
    );
    assert_eq!(
        layout_at_density(&mut world, entity, None),
        Some([960.0, 540.0])
    );
}

#[test]
fn constant_physical_size_saves_and_loads() {
    use acacia_node::{NodeDimension, load_node, save_world_node, to_toml_string};

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(UIPlugin);
    let document = AssetId::new();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::General);
    app.world.add_component(
        entity,
        UICanvas {
            scale_mode: CanvasScaleMode::ConstantPhysicalSize,
            ..overlay_canvas(Handle::<CompiledUIDocument>::new(document))
        },
    );
    let node_file = save_world_node(&app.world, uuid::Uuid::new_v4(), "UINode", &[entity])
        .expect("ui components should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");
    assert!(toml.contains("ConstantPhysicalSize"), "{toml}");

    let mut loaded_app = App::new();
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(UIPlugin);
    let registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &registry, &toml).expect("canvas should load");
    let scale_mode = load
        .root_entities
        .iter()
        .find_map(|&entity| {
            loaded_app
                .world
                .get_component::<UICanvas>(entity)
                .map(|canvas| canvas.scale_mode)
        })
        .expect("ui canvas should load");
    assert_eq!(scale_mode, CanvasScaleMode::ConstantPhysicalSize);
}
