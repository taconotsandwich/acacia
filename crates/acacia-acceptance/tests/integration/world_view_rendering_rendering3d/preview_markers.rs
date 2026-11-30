use acacia_core::AssetId;
use acacia_render3d::components::MeshFilter3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::preview_markers::chain;
use glam::Vec3;

// The bind chain sits above the ground plane: on it, the grid's red X axis
// would cover the orange markers in the rasterized preview.
#[test]
fn preview_markers_rasterize_and_reloading_the_world_replaces_them() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(256, 256, gpu);
    let world = acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: AssetId::new().uuid(),
            name: "Skeleton preview".into(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![acacia_node::NodeData {
            id: AssetId::new().uuid(),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    let render = |renderer: &mut ViewportRenderer| {
        renderer
            .capture_frame(
                acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap()
    };
    renderer.reload_world(&world).unwrap();
    let root_entities = renderer.world_entity_count();
    renderer.show_preview_markers(&chain(Vec3::ZERO, Vec3::Y, 0), true);
    assert_eq!(renderer.world_entity_count(), root_entities + 3);
    let old_entities = renderer.world_entities.clone();
    let rest = render(&mut renderer);
    renderer.reload_world(&world).unwrap();
    assert_eq!(renderer.world_entity_count(), root_entities);
    for entity in old_entities {
        assert!(
            renderer
                .app
                .world
                .get_component::<MeshFilter3D>(entity)
                .is_none()
        );
    }
    renderer.show_preview_markers(&chain(Vec3::Y, Vec3::new(1.0, 1.0, 0.0), 1), false);
    assert_eq!(renderer.world_entity_count(), root_entities + 3);
    let bind = render(&mut renderer);
    let changed = rest
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bind.as_chunks::<4>().0)
        .filter(|(rest, bind)| rest != bind)
        .count();
    assert!(
        changed > 32,
        "changing rest to bind must change rendered pixels; changed {changed}"
    );
    renderer.reload_world(&world).unwrap();
    assert_eq!(renderer.world_entity_count(), root_entities);
    let empty = render(&mut renderer);
    let blue = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|rgba| u16::from(rgba[2]) > u16::from(rgba[0]) + 30 && rgba[2] > rgba[1])
            .count()
    };
    let orange = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|rgba| u16::from(rgba[0]) > u16::from(rgba[2]) + 30 && rgba[0] > rgba[1])
            .count()
    };
    assert!(
        blue(&rest) > blue(&empty) + 32,
        "the rest pose must rasterize blue markers; rest {}, empty {}",
        blue(&rest),
        blue(&empty)
    );
    assert!(
        orange(&bind) > orange(&empty) + 32,
        "the bind pose must rasterize orange markers; bind {}, empty {}",
        orange(&bind),
        orange(&empty)
    );
}
