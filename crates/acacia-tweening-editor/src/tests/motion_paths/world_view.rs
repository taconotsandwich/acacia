use super::*;
use acacia_app::App;
use acacia_ecs::{GlobalTransform3D, LocalTransform3D, Parent};
use acacia_editor::state::EditorState;
use acacia_editor::theme::viewport::ViewportPalette;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{WorldViewInfo, WorldViewProjection};
use acacia_tween::{TweenClip, TweenTarget};
use glam::Mat4;

#[path = "editing.rs"]
mod editing;

const SCALE: f64 = 2.0;
const PIXELS_PER_UNIT: f32 = 10.0;
const ORIGIN_PX: [f32; 2] = [100.0, 100.0];
const A_END: Vec3 = Vec3::new(10.0, 0.0, 0.0);
const B_END: Vec3 = Vec3::new(0.0, 5.0, 0.0);

/// An orthographic view: one world unit is ten buffer pixels, x to the
/// right and y up from `ORIGIN_PX`.
struct Flat;

impl WorldViewProjection for Flat {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        None
    }
    fn view_projection_3d(&self) -> Mat4 {
        Mat4::IDENTITY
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
        Some(pixel(world))
    }
}

fn pixel(world: Vec3) -> [f32; 2] {
    [
        ORIGIN_PX[0] + world.x * PIXELS_PER_UNIT,
        ORIGIN_PX[1] - world.y * PIXELS_PER_UNIT,
    ]
}

#[derive(Debug, PartialEq)]
enum Paint {
    Line {
        from: [f32; 2],
        to: [f32; 2],
        width: f32,
        color: [u8; 4],
    },
    Disc {
        center: [f32; 2],
        diameter: f32,
        color: [u8; 4],
    },
    Ring {
        center: [f32; 2],
        diameter: f32,
        thickness: f32,
        color: [u8; 4],
    },
}

#[derive(Default)]
struct Recording(Vec<Paint>);

impl WorldViewGuidePainter for Recording {
    fn shows(&self, _: acacia_editor_protocol::viewport::GizmoKind) -> bool {
        true
    }
    fn rectangle_2d(&mut self, _: [f32; 4], _: &acacia_ecs::GlobalTransform2D, _: Vec2, _: [u8; 4]) {}
    fn rectangle_3d(&mut self, _: &GlobalTransform3D, _: Vec2, _: glam::Mat4, _: [u8; 4]) {}
    fn segment_3d(&mut self, _: Vec3, _: Vec3, _: glam::Mat4, _: [u8; 4]) {}
    fn screen_rectangle(&mut self, _: [u32; 4], _: [u8; 4]) {}
    fn screen_line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: [u8; 4]) {
        self.0.push(Paint::Line { from, to, width, color });
    }
    fn screen_disc(&mut self, center: [f32; 2], diameter: f32, color: [u8; 4]) {
        self.0.push(Paint::Disc {
            center,
            diameter,
            color,
        });
    }
    fn screen_ring(&mut self, center: [f32; 2], diameter: f32, thickness: f32, color: [u8; 4]) {
        self.0.push(Paint::Ring {
            center,
            diameter,
            thickness,
            color,
        });
    }
}

struct Scene {
    world: World,
    nodes: HashMap<Entity, String>,
    extension: TweenMotionPaths,
    palette: ViewportPalette,
}

fn node(world: &mut World, local: LocalTransform3D) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, local);
    world.add_component(entity, GlobalTransform3D::default());
    entity
}

fn world() -> World {
    let mut app = App::new();
    app.world.register_component::<LocalTransform3D>("LocalTransform3D");
    app.world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    app.world.register_component::<Parent>("Parent");
    app.world
}

fn move_to(name: &str, to: Vec3) -> TweenClip {
    TweenClip::to(TweenTarget::<Vec3>::named(name).unwrap(), to, 1.0, Default::default()).unwrap()
}

fn binding(name: &str, node: &str) -> TweenPreviewBinding {
    TweenPreviewBinding {
        name: name.into(),
        node_id: node.into(),
        target: TweenPreviewTarget::Transform(TransformProperty::LocalPosition3D),
    }
}

fn key(binding: &str, track: &str, clip: &str, node: usize, value: Vec3) -> MotionKey {
    MotionKey {
        binding: binding.into(),
        track: track.into(),
        clip: clip.into(),
        node,
        value: value.to_array().to_vec(),
    }
}

fn view(clip: &TweenClip, bindings: Vec<TweenPreviewBinding>, keys: Vec<MotionKey>) -> TweenMotionView {
    TweenMotionView {
        asset_id: "asset".into(),
        revision: "revision".into(),
        clip: clip.serialize().unwrap(),
        bindings,
        keys,
    }
}

impl Scene {
    /// Two nodes, each moved by its own clip of a sequence: `a` under the
    /// track `T1` along x to 10 and `b` under `T2` along y to 5.
    fn two_tracks() -> Self {
        let mut world = world();
        let a = node(&mut world, LocalTransform3D::default());
        let b = node(&mut world, LocalTransform3D::default());
        let clip = TweenClip::sequence()
            .join(move_to("a", A_END))
            .unwrap()
            .join(move_to("b", B_END))
            .unwrap();
        let view = view(
            &clip,
            vec![binding("a", "node-a"), binding("b", "node-b")],
            vec![
                key("a", "T1", "Vector3#1", 1, A_END),
                key("b", "T2", "Vector3#2", 2, B_END),
            ],
        );
        Self::with(world, HashMap::from([(a, "node-a".into()), (b, "node-b".into())]), view)
    }

    fn with(mut world: World, nodes: HashMap<Entity, String>, view: TweenMotionView) -> Self {
        let mut extension = TweenMotionPaths::default();
        let mut snapshot = EditorState::default().snapshot();
        snapshot.extensions.insert(view);
        extension.sync_snapshot(&mut world, &nodes, &snapshot);
        Self {
            world,
            nodes,
            extension,
            palette: ViewportPalette::from_theme(),
        }
    }

    fn select(&mut self, track: &str, clip: &str, playhead: f32) {
        let view = self.extension.source.as_ref().unwrap().view.clone();
        let mut snapshot = EditorState::default().snapshot();
        snapshot.extensions.insert(view);
        snapshot.timeline_selection.track = track.into();
        snapshot.timeline_selection.clip = clip.into();
        snapshot.timeline_selection.playhead = playhead;
        self.extension.sync_snapshot(&mut self.world, &self.nodes, &snapshot);
    }

    fn info(&self) -> WorldViewInfo {
        WorldViewInfo {
            width: 400,
            height: 400,
            scale_factor: SCALE,
            surface: WorldViewSurface::Editor,
            view_mode: ViewportViewMode::D3,
            navigation_overlay_visible: false,
            palette: self.palette,
        }
    }

    fn paint(&self) -> Vec<Paint> {
        let context = WorldViewContext {
            world: &self.world,
            info: self.info(),
            selection: &[],
            entity_to_node: &self.nodes,
            projection: &Flat,
        };
        let mut painter = Recording::default();
        self.extension.draw_guides(&context, &mut painter);
        painter.0
    }

    fn pointer(&mut self, phase: WorldViewPointerPhase, position: [f32; 2]) -> WorldViewPointerOutcome {
        let context = WorldViewContext {
            world: &self.world,
            info: self.info(),
            selection: &[],
            entity_to_node: &self.nodes,
            projection: &Flat,
        };
        self.extension.pointer(&context, WorldViewPointer { phase, position })
    }

    /// Where the extension places the view's move gizmo on `surface`.
    fn anchor(&self, surface: WorldViewSurface) -> Option<WorldViewGizmoAnchor> {
        let context = WorldViewContext {
            world: &self.world,
            info: WorldViewInfo { surface, ..self.info() },
            selection: &[],
            entity_to_node: &self.nodes,
            projection: &Flat,
        };
        self.extension.gizmo_anchor(&context)
    }

    /// Move the view's gizmo, as a drag of it does.
    fn gizmo(&mut self, phase: WorldViewGizmoPhase, position: Vec3) -> WorldViewPointerOutcome {
        let context = WorldViewContext {
            world: &self.world,
            info: self.info(),
            selection: &[],
            entity_to_node: &self.nodes,
            projection: &Flat,
        };
        self.extension.gizmo_moved(&context, phase, position)
    }
}

#[derive(Clone, Copy)]
struct Segment {
    from: [f32; 2],
    to: [f32; 2],
    width: f32,
    color: [u8; 4],
}

fn lines(paint: &[Paint]) -> Vec<Segment> {
    paint
        .iter()
        .filter_map(|paint| match *paint {
            Paint::Line { from, to, width, color } => Some(Segment { from, to, width, color }),
            _ => None,
        })
        .collect()
}

fn discs(paint: &[Paint]) -> Vec<([f32; 2], f32, [u8; 4])> {
    paint
        .iter()
        .filter_map(|paint| match paint {
            Paint::Disc {
                center,
                diameter,
                color,
            } => Some((*center, *diameter, *color)),
            _ => None,
        })
        .collect()
}

#[test]
fn each_position_track_draws_a_path_of_sampled_segments_1_5_px_wide() {
    let scene = Scene::two_tracks();
    assert_eq!(scene.extension.sampled.paths.len(), 2);
    for path in &scene.extension.sampled.paths {
        assert_eq!(path.points.len(), 64);
    }
    let paint = scene.paint();
    let path_lines: Vec<_> = lines(&paint)
        .into_iter()
        .filter(|line| line.width == 1.5 * SCALE as f32)
        .collect();
    assert_eq!(path_lines.len(), 2 * 63);
    let first = &scene.extension.sampled.paths[0];
    assert_eq!(first.points[0], Vec3::ZERO);
    assert_eq!(first.points[63], Vec3::new(10.0, 0.0, 0.0));
}

#[test]
fn the_path_of_the_selected_track_is_accent_and_the_others_text_2_at_three_quarters() {
    let mut scene = Scene::two_tracks();
    let accent = rgba_u8(scene.palette.accent);
    let quiet = rgba_u8(scene.palette.text_2);
    let quiet = [quiet[0], quiet[1], quiet[2], 191];
    // `a` runs along x at the origin's height; every segment of `b` climbs.
    let path_color = |scene: &Scene, horizontal: bool| {
        let paint = scene.paint();
        let colors = lines(&paint)
            .into_iter()
            .filter(|line| line.width == 1.5 * SCALE as f32)
            .filter(|line| (line.from[1] == ORIGIN_PX[1] && line.to[1] == ORIGIN_PX[1]) == horizontal)
            .map(|line| line.color)
            .collect::<Vec<_>>();
        assert_eq!(colors.len(), 63);
        assert!(colors.windows(2).all(|pair| pair[0] == pair[1]));
        colors[0]
    };
    scene.select("T1", "", 0.0);
    assert_eq!(path_color(&scene, true), accent);
    assert_eq!(path_color(&scene, false), quiet);
    scene.select("T2", "", 0.0);
    assert_eq!(path_color(&scene, true), quiet);
    assert_eq!(path_color(&scene, false), accent);
    scene.select("", "", 0.0);
    assert_eq!(path_color(&scene, true), quiet);
    assert_eq!(path_color(&scene, false), quiet);
}

#[test]
fn keys_are_7_px_text_discs_and_the_selected_key_is_accent_with_a_10_px_ring() {
    let mut scene = Scene::two_tracks();
    let text = rgba_u8(scene.palette.text);
    let accent = rgba_u8(scene.palette.accent);
    scene.select("T1", "", -0.0);
    let paint = scene.paint();
    let key_discs: Vec<_> = discs(&paint)
        .into_iter()
        .filter(|disc| disc.1 == 7.0 * SCALE as f32)
        .collect();
    assert_eq!(key_discs, [(pixel(A_END), 14.0, text), (pixel(B_END), 14.0, text)]);
    assert!(!paint.iter().any(|paint| matches!(paint, Paint::Ring { .. })));

    scene.select("T1", "Vector3#1", 0.0);
    let paint = scene.paint();
    let key_discs: Vec<_> = discs(&paint)
        .into_iter()
        .filter(|disc| disc.1 == 7.0 * SCALE as f32)
        .collect();
    assert_eq!(key_discs, [(pixel(A_END), 14.0, accent), (pixel(B_END), 14.0, text)]);
    let rings: Vec<_> = paint
        .iter()
        .filter(|paint| matches!(paint, Paint::Ring { .. }))
        .collect();
    assert_eq!(
        rings,
        [&Paint::Ring {
            center: pixel(A_END),
            diameter: 20.0,
            thickness: 3.0,
            color: accent
        }]
    );
}

#[test]
fn the_playhead_is_a_9_px_accent_disc_on_every_path() {
    let mut scene = Scene::two_tracks();
    let accent = rgba_u8(scene.palette.accent);
    scene.select("", "", 1.0);
    let paint = scene.paint();
    let heads: Vec<_> = discs(&paint)
        .into_iter()
        .filter(|disc| disc.1 == 9.0 * SCALE as f32)
        .collect();
    assert_eq!(heads, [(pixel(A_END), 18.0, accent), (pixel(B_END), 18.0, accent)]);
    scene.select("", "", 0.0);
    let paint = scene.paint();
    let heads: Vec<_> = discs(&paint).into_iter().filter(|disc| disc.1 == 18.0).collect();
    assert_eq!(
        heads.iter().map(|head| head.0).collect::<Vec<_>>(),
        [pixel(Vec3::ZERO); 2]
    );
}

#[test]
fn the_views_move_gizmo_sits_on_the_selected_key_and_the_paths_draw_no_handle_of_their_own() {
    let mut scene = Scene::two_tracks();
    assert_eq!(scene.anchor(WorldViewSurface::Editor), None);
    scene.select("T1", "Vector3#1", 0.0);
    assert_eq!(
        scene.anchor(WorldViewSurface::Editor),
        Some(WorldViewGizmoAnchor {
            position: A_END,
            locked: [false; 3],
        })
    );
    assert_eq!(scene.anchor(WorldViewSurface::Runtime), None);
    assert!(
        lines(&scene.paint())
            .iter()
            .all(|line| line.width == 1.5 * SCALE as f32),
        "only the paths draw lines"
    );
    scene.select("", "", 0.0);
    assert_eq!(scene.anchor(WorldViewSurface::Editor), None);
}

#[test]
fn the_gizmo_keeps_a_2d_key_in_its_plane() {
    let mut scene = Scene::two_tracks();
    scene.select("T1", "Vector3#1", 0.0);
    scene.extension.sampled.keys[0].dimension = Dimension::D2;
    let anchor = scene
        .anchor(WorldViewSurface::Editor)
        .expect("the gizmo sits on the key");
    assert_eq!(anchor.locked, [false, false, true]);
}

#[test]
fn nothing_draws_without_a_sampled_tween_or_off_the_editor_surface() {
    let mut scene = Scene::two_tracks();
    let mut info = scene.info();
    info.surface = WorldViewSurface::Runtime;
    let context = WorldViewContext {
        world: &scene.world,
        info,
        selection: &[],
        entity_to_node: &scene.nodes,
        projection: &Flat,
    };
    let mut painter = Recording::default();
    scene.extension.draw_guides(&context, &mut painter);
    assert!(painter.0.is_empty());
    let snapshot = EditorState::default().snapshot();
    scene.extension.sync_snapshot(&mut scene.world, &scene.nodes, &snapshot);
    assert!(scene.paint().is_empty());
}

#[test]
fn a_clip_that_cannot_play_in_the_world_draws_nothing() {
    let mut world = world();
    let a = node(&mut world, LocalTransform3D::default());
    let view = view(
        &move_to("a", A_END),
        vec![binding("a", "missing")],
        vec![key("a", "T1", "Vector3#1", 1, A_END)],
    );
    let scene = Scene::with(world, HashMap::from([(a, "node-a".into())]), view);
    assert!(scene.paint().is_empty());
}

#[test]
fn pressing_a_key_selects_its_clip_and_a_press_elsewhere_is_left_alone() {
    let mut scene = Scene::two_tracks();
    let near = [pixel(B_END)[0] + 3.0, pixel(B_END)[1] - 4.0];
    let outcome = scene.pointer(WorldViewPointerPhase::Press, near);
    assert_eq!(
        outcome,
        WorldViewPointerOutcome::Gesture(WorldViewGesture {
            package: "acacia-tweening",
            payload: MotionGesture::SelectKey {
                revision: "revision".into(),
                track: "T2".into(),
                clip: "Vector3#2".into(),
            }
            .to_json(),
        })
    );
    assert_eq!(
        scene.pointer(WorldViewPointerPhase::Drag, near),
        WorldViewPointerOutcome::Captured
    );
    assert_eq!(
        scene.pointer(WorldViewPointerPhase::Release, near),
        WorldViewPointerOutcome::Captured
    );
    assert_eq!(
        scene.pointer(WorldViewPointerPhase::Release, near),
        WorldViewPointerOutcome::Ignored
    );
    let far = [pixel(B_END)[0] + 12.0, pixel(B_END)[1]];
    assert_eq!(
        scene.pointer(WorldViewPointerPhase::Press, far),
        WorldViewPointerOutcome::Ignored
    );
    assert_eq!(
        scene.pointer(WorldViewPointerPhase::Drag, far),
        WorldViewPointerOutcome::Ignored
    );
}

#[test]
fn dragging_the_gizmo_moves_the_key_and_releasing_it_edits_the_value() {
    let mut scene = Scene::two_tracks();
    scene.select("T1", "Vector3#1", 0.0);
    let moved = Vec3::new(12.0, 0.0, 0.0);
    assert_eq!(
        scene.gizmo(WorldViewGizmoPhase::Drag, moved),
        WorldViewPointerOutcome::Captured
    );
    assert!(
        discs(&scene.paint())
            .iter()
            .any(|disc| disc.0 == pixel(moved) && disc.1 == 14.0),
        "the key draws where the gizmo has it"
    );
    assert_eq!(scene.anchor(WorldViewSurface::Editor).unwrap().position, moved);
    assert_eq!(
        scene.gizmo(WorldViewGizmoPhase::Release, moved),
        WorldViewPointerOutcome::Gesture(WorldViewGesture {
            package: "acacia-tweening",
            payload: MotionGesture::MoveKey {
                revision: "revision".into(),
                asset_id: "asset".into(),
                node: 1,
                value: vec![12.0, 0.0, 0.0],
            }
            .to_json(),
        })
    );
    assert!(scene.extension.drag.is_none());
}

#[test]
fn a_gizmo_let_go_where_it_began_edits_nothing_and_a_cancelled_one_puts_the_key_back() {
    let mut scene = Scene::two_tracks();
    scene.select("T1", "Vector3#1", 0.0);
    assert_eq!(
        scene.gizmo(WorldViewGizmoPhase::Release, A_END),
        WorldViewPointerOutcome::Captured
    );
    scene.gizmo(WorldViewGizmoPhase::Drag, Vec3::new(14.0, 0.0, 0.0));
    assert_eq!(
        scene.gizmo(WorldViewGizmoPhase::Cancel, A_END),
        WorldViewPointerOutcome::Ignored
    );
    assert!(scene.extension.drag.is_none());
    assert_eq!(scene.anchor(WorldViewSurface::Editor).unwrap().position, A_END);
    scene.select("", "", 0.0);
    assert_eq!(
        scene.gizmo(WorldViewGizmoPhase::Drag, Vec3::new(14.0, 0.0, 0.0)),
        WorldViewPointerOutcome::Ignored,
        "without a selected key the gizmo moves nothing"
    );
    assert!(scene.extension.drag.is_none());
}

#[test]
fn a_local_key_is_placed_and_edited_in_its_parents_frame() {
    let mut world = world();
    let parent = node(
        &mut world,
        LocalTransform3D {
            position: Vec3::new(5.0, 0.0, 0.0),
            scale: Vec3::splat(2.0),
            ..Default::default()
        },
    );
    let child = node(&mut world, LocalTransform3D::default());
    world.add_component(child, Parent(parent));
    world.propagate_transforms_3d();
    let view = view(
        &move_to("a", A_END),
        vec![binding("a", "node-a")],
        vec![key("a", "T1", "Vector3#1", 1, A_END)],
    );
    let mut scene = Scene::with(world, HashMap::from([(child, "node-a".into())]), view);
    assert_eq!(scene.extension.sampled.keys[0].world, Vec3::new(25.0, 0.0, 0.0));
    assert_eq!(scene.extension.sampled.paths[0].points[63], Vec3::new(25.0, 0.0, 0.0));
    scene.select("T1", "Vector3#1", 0.0);
    let moved = Vec3::new(27.0, 0.0, 0.0);
    scene.gizmo(WorldViewGizmoPhase::Drag, moved);
    let released = scene.gizmo(WorldViewGizmoPhase::Release, moved);
    let WorldViewPointerOutcome::Gesture(gesture) = released else {
        panic!("the drag edits the key");
    };
    assert_eq!(
        MotionGesture::from_json(&gesture.payload),
        Some(MotionGesture::MoveKey {
            revision: "revision".into(),
            asset_id: "asset".into(),
            node: 1,
            value: vec![11.0, 0.0, 0.0],
        })
    );
}

#[test]
fn the_playhead_lies_between_the_two_samples_around_its_time() {
    let mut scene = Scene::two_tracks();
    scene.select("", "", 0.5);
    let path = &scene.extension.sampled.paths[0];
    assert_eq!(
        scene.extension.playhead(path),
        Some(path.points[31].lerp(path.points[32], 0.5))
    );
    scene.select("", "", 0.25);
    let path = &scene.extension.sampled.paths[0];
    assert_eq!(
        scene.extension.playhead(path),
        Some(path.points[15].lerp(path.points[16], 0.75))
    );
    scene.select("", "", 5.0);
    let path = &scene.extension.sampled.paths[0];
    assert_eq!(scene.extension.playhead(path), path.points.last().copied());
}

#[test]
fn a_world_position_target_needs_no_parent_frame_and_a_changed_tween_drops_the_drag() {
    let mut scene = Scene::two_tracks();
    scene.select("T1", "Vector3#1", 0.0);
    scene.gizmo(WorldViewGizmoPhase::Drag, Vec3::new(12.0, 0.0, 0.0));
    assert!(scene.extension.drag.is_some());
    let mut view = scene.extension.source.as_ref().unwrap().view.clone();
    view.revision = "edited".into();
    let mut snapshot = EditorState::default().snapshot();
    snapshot.extensions.insert(view);
    scene.extension.sync_snapshot(&mut scene.world, &scene.nodes, &snapshot);
    assert!(scene.extension.drag.is_none());
}
