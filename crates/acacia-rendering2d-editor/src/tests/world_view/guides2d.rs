use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, Entity, FilterMode, Rect, TextureColorSpace, TextureWrapMode, Vector2, Vector2Int};
use acacia_ecs::{Transform2D, World, WorldTransform2D, WorldTransform3D};
use acacia_editor::session::EditorSession;
use acacia_editor::state::{EditorState, Node, NodeDimension};
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewGuidePainter, WorldViewInfo, WorldViewPointer,
    WorldViewPointerOutcome, WorldViewPointerPhase, WorldViewProjection, WorldViewSurface,
};
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_editor_theme::viewport::{ViewportPalette, rgba_u8};
use acacia_loader::Handle;
use acacia_node::{NodeHeader, NodeSettings};
use acacia_render2d::{
    Camera2D, PixelFramingMode, PixelScalingMode, PixelsPerUnit, Sprite, SpriteDrawMode, SpriteRenderer,
};
use glam::{Vec2, Vec3, Vec4};
use uuid::Uuid;

use super::Guides2dExtension;
use crate::sprite_gesture;
use crate::world_view::view::Editor2dCameraEntity;

type RecordedLine = ([f32; 2], [f32; 2], f32, [u8; 4]);

struct RecordingPainter {
    show_camera: bool,
    lines: Vec<RecordedLine>,
    discs: Vec<([f32; 2], f32, [u8; 4])>,
    rings: Vec<([f32; 2], f32, f32, [u8; 4])>,
}

impl Default for RecordingPainter {
    fn default() -> Self {
        Self {
            show_camera: true,
            lines: Vec::new(),
            discs: Vec::new(),
            rings: Vec::new(),
        }
    }
}

impl WorldViewGuidePainter for RecordingPainter {
    fn shows(&self, kind: GizmoKind) -> bool {
        if kind == GizmoKind::Camera {
            self.show_camera
        } else {
            true
        }
    }
    fn rectangle_2d(&mut self, _: [f32; 4], _: &WorldTransform2D, _: Vec2, _: [u8; 4]) {}
    fn rectangle_3d(&mut self, _: &WorldTransform3D, _: Vec2, _: [u8; 4]) {}
    fn segment_3d(&mut self, _: Vec3, _: Vec3, _: [u8; 4]) {}
    fn screen_rectangle(&mut self, _: [u32; 4], _: [u8; 4]) {}
    fn screen_line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: [u8; 4]) {
        self.lines.push((from, to, width, color));
    }
    fn screen_disc(&mut self, center: [f32; 2], diameter: f32, color: [u8; 4]) {
        self.discs.push((center, diameter, color));
    }
    fn screen_ring(&mut self, center: [f32; 2], diameter: f32, thickness: f32, color: [u8; 4]) {
        self.rings.push((center, diameter, thickness, color));
    }
}

struct OrthoProjection {
    rect: [f32; 4],
    width: f32,
    height: f32,
}

impl WorldViewProjection for OrthoProjection {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        Some(self.rect)
    }
    fn screen_camera_preview_rect(&self) -> Option<(Entity, [u32; 4])> {
        None
    }
    fn screen_camera_rect(&self, _: Entity) -> Option<[u32; 4]> {
        None
    }
    fn viewport_frame_rect(&self) -> Option<[u32; 4]> {
        None
    }
    fn screen_point(&self, world: Vec3) -> Option<[f32; 2]> {
        let [min_x, min_y, max_x, max_y] = self.rect;
        let x = (world.x - min_x) / (max_x - min_x) * self.width;
        let y = (max_y - world.y) / (max_y - min_y) * self.height;
        Some([x, y])
    }
}

fn editor_2d_info() -> WorldViewInfo {
    WorldViewInfo {
        width: 400,
        height: 400,
        scale_factor: 1.0,
        surface: WorldViewSurface::Editor,
        view_mode: ViewportViewMode::D2,
        navigation_overlay_visible: false,
        palette: ViewportPalette::from_theme(),
    }
}

fn make_loaded_sprite(pixels_per_unit: f32, border: Option<Vec4>) -> Handle<Sprite> {
    let atlas_id = AssetId::from_uuid(Uuid::from_u128(0xA71A_5099));
    let atlas = Handle::from_loaded(
        atlas_id,
        Arc::new(acacia_render2d::engine::texture_atlas_from_data(
            acacia_render2d::engine::TextureAtlasData {
                key: "test://guides-atlas".to_string(),
                width: 32,
                height: 32,
                ..Default::default()
            },
        )),
    );
    let sprite_id = AssetId::from_uuid(Uuid::from_u128(0x5B21_7E99));
    let sprite = acacia_render2d::engine::sprite_from_data(acacia_render2d::engine::SpriteData {
        atlas,
        rect: Rect::new(0.0, 0.0, 32.0, 32.0),
        trim_rect: None,
        pivot: Vec2::splat(0.5),
        pixels_per_unit,
        border,
        mesh: None,
        physics_shape: None,
        normal_map: None,
        color_space: TextureColorSpace::Srgb,
        premultiplied: true,
        filter: FilterMode::Nearest,
        wrap: TextureWrapMode::Clamp,
    });
    Handle::from_loaded(sprite_id, Arc::new(sprite))
}

fn sprite_session(node_id: &str) -> EditorSession {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "main".to_string(),
        format_version: acacia_node::NODE_FILE_FORMAT,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/main.acacia", &header);
    state.set_component_manifest(acacia_editor_manifest::build_builtin_manifest().unwrap());
    let mut fields = acacia_binary::Table::new();
    fields.insert("UseAssetPivot".into(), acacia_binary::Value::Boolean(true));
    fields.insert("PivotX".into(), acacia_binary::Value::Float(0.5));
    fields.insert("PivotY".into(), acacia_binary::Value::Float(0.5));
    fields.insert("DrawMode".into(), acacia_binary::Value::String("Sliced".into()));
    fields.insert("SizeX".into(), acacia_binary::Value::Float(4.0));
    fields.insert("SizeY".into(), acacia_binary::Value::Float(2.0));
    let mut node = Node::new_with_dimension(node_id, "Sprite", NodeDimension::D2).with_transform_2d(Default::default());
    node.components
        .insert("SpriteRenderer".to_string(), acacia_binary::Value::Table(fields));
    state.set_nodes(vec![node]);
    state.select_node(node_id);
    EditorSession::from_state(state)
}

#[test]
fn camera_2d_safe_frame_brackets_draw_only_for_non_free_authored_cameras() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(PixelsPerUnit::new(16.0));

    let editor_cam = world.spawn();
    world.add_component(
        editor_cam,
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
            .with_reference_resolution(Vector2Int::new(320, 180))
            .expect("valid reference resolution"),
    );
    world.add_component(editor_cam, Transform2D::identity().to_world());
    world.insert_resource(Editor2dCameraEntity(editor_cam));

    let authored = world.spawn();
    world.add_component(
        authored,
        Camera2D::default()
            .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
            .with_framing_mode(PixelFramingMode::Expand)
            .with_reference_resolution(Vector2Int::new(160, 160))
            .expect("valid reference resolution"),
    );
    world.add_component(authored, Transform2D::identity().to_world());

    let free_cam = world.spawn();
    world.add_component(free_cam, Camera2D::default().with_scaling_mode(PixelScalingMode::Free));
    world.add_component(free_cam, Transform2D::identity().to_world());

    let mut entity_to_node = HashMap::new();
    entity_to_node.insert(authored, "cam-node".to_string());
    let projection = OrthoProjection {
        rect: [-10.0, -10.0, 10.0, 10.0],
        width: 400.0,
        height: 400.0,
    };
    let ext = Guides2dExtension::default();

    let mut painter = RecordingPainter::default();
    let selected = vec!["cam-node".to_string()];
    let ctx = WorldViewContext {
        world: &world,
        info: editor_2d_info(),
        selection: &selected,
        entity_to_node: &entity_to_node,
        projection: &projection,
    };
    ext.draw_guides(&ctx, &mut painter);
    assert_eq!(
        painter.lines.len(),
        8,
        "one non-Free authored Camera2D draws 8 corner bracket ticks"
    );
    let expected_selected = rgba_u8(ctx.info.palette.guide(true));
    assert!(painter.lines.iter().all(|(_, _, _, color)| *color == expected_selected));

    // Hiding Camera gizmos suppresses the brackets.
    let mut hidden_painter = RecordingPainter {
        show_camera: false,
        ..Default::default()
    };
    ext.draw_guides(&ctx, &mut hidden_painter);
    assert!(hidden_painter.lines.is_empty());
}

#[test]
fn selected_sprite_draws_pivot_nine_slice_and_size_handles() {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(PixelsPerUnit::new(16.0));

    let sprite = make_loaded_sprite(16.0, Some(Vec4::new(4.0, 4.0, 4.0, 4.0)));
    let entity = world.spawn();
    world.insert(
        entity,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite)
            .with_draw_mode(SpriteDrawMode::Sliced)
            .with_size(Vector2::new(4.0, 2.0))
            .unwrap(),
    );
    world.insert(entity, Transform2D::identity().to_world());

    let mut entity_to_node = HashMap::new();
    entity_to_node.insert(entity, "sprite-1".to_string());
    let selection = vec!["sprite-1".to_string()];
    let projection = OrthoProjection {
        rect: [-4.0, -4.0, 4.0, 4.0],
        width: 400.0,
        height: 400.0,
    };
    let ext = Guides2dExtension::default();
    let mut painter = RecordingPainter::default();
    let ctx = WorldViewContext {
        world: &world,
        info: editor_2d_info(),
        selection: &selection,
        entity_to_node: &entity_to_node,
        projection: &projection,
    };
    ext.draw_guides(&ctx, &mut painter);

    assert_eq!(painter.rings.len(), 1, "selected sprite draws pivot ring");
    assert_eq!(painter.discs.len(), 8, "Sliced sprite draws 8 outer size handles");
    // 4 inner 9-slice lines + 2 pivot crosshair lines.
    assert_eq!(painter.lines.len(), 6);
    assert_eq!(painter.rings[0].3, rgba_u8(ctx.info.palette.accent));
}

#[test]
fn pivot_and_sliced_size_drags_commit_single_undoable_edits_with_pixel_snap() {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(PixelsPerUnit::new(16.0));

    let sprite = make_loaded_sprite(16.0, Some(Vec4::splat(4.0)));
    let entity = world.spawn();
    world.insert(
        entity,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite)
            .with_draw_mode(SpriteDrawMode::Sliced)
            .with_size(Vector2::new(4.0, 2.0))
            .unwrap(),
    );
    world.insert(entity, Transform2D::identity().to_world());

    let node_id = Uuid::new_v4().to_string();
    let mut entity_to_node = HashMap::new();
    entity_to_node.insert(entity, node_id.clone());
    let selection = vec![node_id.clone()];
    let projection = OrthoProjection {
        rect: [-4.0, -4.0, 4.0, 4.0],
        width: 400.0,
        height: 400.0,
    };

    let mut ext = Guides2dExtension::default();
    let mut session = sprite_session(&node_id);

    // 1. Drag pivot from world (0, 0) -> screen (200, 200) to world (1.0, 0.5) -> screen (250, 175).
    // On a (4.0, 2.0) sprite centered at pivot (0.5, 0.5), local (1.0, 0.5) => pivot (0.75, 0.75).
    let ctx = WorldViewContext {
        world: &world,
        info: editor_2d_info(),
        selection: &selection,
        entity_to_node: &entity_to_node,
        projection: &projection,
    };
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: [200.0, 200.0],
            }
        ),
        WorldViewPointerOutcome::Captured
    );
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Drag,
                position: [250.0, 175.0],
            }
        ),
        WorldViewPointerOutcome::Captured
    );
    let outcome = ext.pointer(
        &ctx,
        WorldViewPointer {
            phase: WorldViewPointerPhase::Release,
            position: [250.0, 175.0],
        },
    );
    let WorldViewPointerOutcome::Gesture(gesture) = outcome else {
        panic!("expected pivot gesture, got {outcome:?}");
    };
    assert_eq!(gesture.package, sprite_gesture::PACKAGE);
    assert!(sprite_gesture::apply(&mut session, &gesture.payload).is_success());

    let read_fields = |session: &EditorSession| {
        let snap = session.snapshot();
        let node = snap.nodes.iter().find(|n| n.id == node_id).unwrap();
        let table = node.components.get("SpriteRenderer").unwrap().as_table().unwrap();
        (
            table.get("UseAssetPivot").unwrap().as_bool().unwrap(),
            table.get("PivotX").unwrap().as_float().unwrap(),
            table.get("PivotY").unwrap().as_float().unwrap(),
            table.get("SizeX").unwrap().as_float().unwrap(),
            table.get("SizeY").unwrap().as_float().unwrap(),
        )
    };
    let (use_asset, px, py, _, _) = read_fields(&session);
    assert!(!use_asset);
    assert!((px - 0.75).abs() < 1e-4, "px={px}");
    assert!((py - 0.75).abs() < 1e-4, "py={py}");
    assert!(session.undo().is_success());
    let (use_asset, px, py, _, _) = read_fields(&session);
    assert!(use_asset, "single undo restores UseAssetPivot");
    assert!((px - 0.5).abs() < 1e-4);
    assert!((py - 0.5).abs() < 1e-4);

    // 2. Enable pixel_snap_2d and drag the +X right-center handle from world (2.0, 0.0)
    // (screen (300, 200)) to world (2.52, 0.0) (screen (326, 200)).
    // Unsnapped width would be 5.04; at PPU=16 (step = 0.0625), 5.04 snaps to 5.0625 (81/16).
    session.set_pixel_snap_2d(true);
    let snap_snapshot = session.snapshot();
    ext.sync_snapshot(&mut world, &entity_to_node, &snap_snapshot);

    let ctx = WorldViewContext {
        world: &world,
        info: editor_2d_info(),
        selection: &selection,
        entity_to_node: &entity_to_node,
        projection: &projection,
    };
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: [300.0, 200.0],
            }
        ),
        WorldViewPointerOutcome::Captured
    );
    let outcome = ext.pointer(
        &ctx,
        WorldViewPointer {
            phase: WorldViewPointerPhase::Release,
            position: [326.0, 200.0],
        },
    );
    let WorldViewPointerOutcome::Gesture(gesture) = outcome else {
        panic!("expected size gesture, got {outcome:?}");
    };
    assert!(sprite_gesture::apply(&mut session, &gesture.payload).is_success());
    let (_, _, _, sx, sy) = read_fields(&session);
    assert!(
        (sx - 5.0625).abs() < 1e-4,
        "expected 1/16 snapped width 5.0625, got {sx}"
    );
    assert!((sy - 2.0).abs() < 1e-4, "unchanged height 2.0, got {sy}");
    assert!(session.undo().is_success());
    let (_, _, _, sx, sy) = read_fields(&session);
    assert!((sx - 4.0).abs() < 1e-4, "single undo restores SizeX");
    assert!((sy - 2.0).abs() < 1e-4, "single undo restores SizeY");
}

#[test]
fn sprite_pivot_and_size_handles_yield_to_transform_gizmo_tools() {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(PixelsPerUnit::new(16.0));

    let sprite = make_loaded_sprite(16.0, Some(Vec4::splat(4.0)));
    let entity = world.spawn();
    world.insert(
        entity,
        acacia_render2d::engine::sprite_renderer_from_handle(sprite)
            .with_draw_mode(SpriteDrawMode::Sliced)
            .with_size(Vector2::new(4.0, 2.0))
            .unwrap(),
    );
    world.insert(entity, Transform2D::identity().to_world());

    let node_id = Uuid::new_v4().to_string();
    let mut entity_to_node = HashMap::new();
    entity_to_node.insert(entity, node_id.clone());
    let selection = vec![node_id.clone()];
    let projection = OrthoProjection {
        rect: [-4.0, -4.0, 4.0, 4.0],
        width: 400.0,
        height: 400.0,
    };

    let mut ext = Guides2dExtension::default();
    let session = sprite_session(&node_id);

    let mut scale_snapshot = session.snapshot();
    scale_snapshot.active_tool = acacia_editor::state::BuiltinTool::Scale.into();
    ext.sync_snapshot(&mut world, &entity_to_node, &scale_snapshot);

    let ctx = WorldViewContext {
        world: &world,
        info: editor_2d_info(),
        selection: &selection,
        entity_to_node: &entity_to_node,
        projection: &projection,
    };
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: [200.0, 200.0],
            }
        ),
        WorldViewPointerOutcome::Ignored,
        "with the Scale tool a press on the pivot must be Ignored so the gizmo receives it"
    );
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: [300.0, 200.0],
            }
        ),
        WorldViewPointerOutcome::Ignored,
        "with the Scale tool a press on a size handle must be Ignored"
    );
    let mut scale_painter = RecordingPainter::default();
    ext.draw_guides(&ctx, &mut scale_painter);
    assert!(
        scale_painter.rings.is_empty() && scale_painter.discs.is_empty(),
        "pivot ring and size discs must stay hidden while the Scale gizmo is active"
    );
    assert_eq!(
        scale_painter.lines.len(),
        4,
        "9-slice border lines remain visible while the Scale gizmo is active"
    );

    let mut select_snapshot = session.snapshot();
    select_snapshot.active_tool = acacia_editor::state::BuiltinTool::Select.into();
    ext.sync_snapshot(&mut world, &entity_to_node, &select_snapshot);
    let ctx = WorldViewContext {
        world: &world,
        info: editor_2d_info(),
        selection: &selection,
        entity_to_node: &entity_to_node,
        projection: &projection,
    };
    assert_eq!(
        ext.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: [200.0, 200.0],
            }
        ),
        WorldViewPointerOutcome::Captured,
        "with the Select tool a press on the pivot must be Captured"
    );
}
