use super::*;

#[test]
fn contain_rgba_nearest_pillarboxes_wide_targets() {
    let source = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
    let resized = contain_rgba_nearest(&source, 2, 2, 4, 2).expect("valid source");
    assert_eq!(
        resized,
        vec![
            0, 0, 0, 255, 1, 2, 3, 255, 4, 5, 6, 255, 0, 0, 0, 255, 0, 0, 0, 255, 7, 8, 9, 255, 10, 11, 12, 255, 0, 0,
            0, 255,
        ]
    );
}

#[test]
fn contain_rgba_nearest_letterboxes_tall_targets() {
    let source = vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255];
    let resized = contain_rgba_nearest(&source, 2, 2, 2, 4).expect("valid source");
    assert_eq!(
        resized,
        vec![
            0, 0, 0, 255, 0, 0, 0, 255, 1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255, 0, 0, 0, 255, 0, 0,
            0, 255,
        ]
    );
}

pub fn authored_camera3d(id: Uuid, priority: i64, enabled: bool) -> NodeData {
    let mut camera = acacia_binary::Table::new();
    camera.insert("Priority".into(), acacia_binary::Value::Integer(priority));
    acacia_node::set_component_table_enabled(&mut camera, enabled);
    let mut node = node_3d(id, [0.0, 0.0, 0.0]);
    node.components
        .insert("Camera3D".into(), acacia_binary::Value::Table(camera));
    node
}

#[test]
fn sync_display_resources_and_resize_track_unchanged_and_height_only_changes() {
    use acacia_editor_host::world_view::WorldView;
    let mut renderer = ViewportRenderer::new_without_gpu(64, 48);
    assert_eq!(<ViewportRenderer as WorldView>::width(&renderer), 64);
    assert_eq!(<ViewportRenderer as WorldView>::height(&renderer), 48);

    crate::viewport::display::sync_display_resources(&mut renderer.app.world, 64, 48, 1.0);
    crate::viewport::display::sync_display_resources(&mut renderer.app.world, 64, 48, 1.0);
    assert!(!renderer.app.world.resource::<acacia_window::WindowState>().resized);

    renderer.resize(64, 96);
    assert_eq!(renderer.view_size(), [64, 96]);
    assert_eq!(<ViewportRenderer as WorldView>::width(&renderer), 64);
    assert_eq!(<ViewportRenderer as WorldView>::height(&renderer), 96);

    renderer.resize(96, 96);
    assert_eq!(renderer.view_size(), [96, 96]);
}

#[test]
fn sync_display_resources_marks_newly_created_window_state_resized() {
    let mut world = acacia_ecs::World::new();
    crate::viewport::display::sync_display_resources(&mut world, 64, 48, 1.0);
    assert!(world.resource::<acacia_window::WindowState>().resized);
}
