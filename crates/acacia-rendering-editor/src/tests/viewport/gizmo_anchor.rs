//! An extension places the view's move gizmo on a point of its own: the
//! gizmo sits there in move mode instead of on the selected node, the
//! pointer hovers and drags it, each move reaches the extension and never
//! the node, Escape puts it back, and a locked axis neither takes a press
//! nor moves.

use acacia_core::engine::ToGlam;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use acacia_core::{NodePose3D, Rect, Vector2};
use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewGesture};
use acacia_gizmos::GizmoSnapSpec;
use glam::Vec2;

use super::*;
use crate::viewport::drawing::OverlayMarks;
use crate::viewport::gizmo2d::{EDITOR_GIZMO_2D_LENGTH_PX, EDITOR_GIZMO_2D_ORIGIN, EDITOR_GIZMO_2D_X};
use crate::viewport::test_support::gizmo::node_at;
use crate::viewport::test_support::install_test_view_3d;

const WIDTH: u32 = 640;
const HEIGHT: u32 = 480;
const NODE: Vec3 = Vec3::new(-2.0, 0.0, 0.0);
const ANCHOR: Vec3 = Vec3::new(2.0, 0.0, 0.0);
/// How far along an axis's handle, in pixels, the pointer takes it.
const ALONG_PX: f32 = 40.0;

/// The moves an anchoring extension heard of.
type Moves = Rc<RefCell<Vec<(WorldViewGizmoPhase, Vec3)>>>;

/// An extension that places the gizmo at its anchor and keeps it where
/// each move leaves it, as an extension editing its point does.
struct Anchoring {
    anchor: Rc<Cell<Option<WorldViewGizmoAnchor>>>,
    moves: Moves,
}

fn released() -> WorldViewPointerOutcome {
    WorldViewPointerOutcome::Gesture(WorldViewGesture {
        package: "anchoring",
        payload: Default::default(),
    })
}

impl WorldViewExtension for Anchoring {
    fn gizmo_anchor(&self, _context: &WorldViewContext<'_>) -> Option<WorldViewGizmoAnchor> {
        self.anchor.get()
    }

    fn gizmo_moved(
        &mut self,
        _context: &WorldViewContext<'_>,
        phase: WorldViewGizmoPhase,
        position: Vec3,
    ) -> WorldViewPointerOutcome {
        self.moves.borrow_mut().push((phase, position));
        if let Some(anchor) = self.anchor.get() {
            self.anchor.set(Some(WorldViewGizmoAnchor { position, ..anchor }));
        }
        match phase {
            WorldViewGizmoPhase::Release => released(),
            WorldViewGizmoPhase::Drag | WorldViewGizmoPhase::Cancel => WorldViewPointerOutcome::Captured,
        }
    }
}

struct Scene {
    renderer: ViewportRenderer,
    anchor: Rc<Cell<Option<WorldViewGizmoAnchor>>>,
    moves: Moves,
}

/// A 3D view of the selected node `hero`, with the move tool, and an
/// extension that places the gizmo at `anchor`.
fn scene(anchor: Option<WorldViewGizmoAnchor>) -> Scene {
    let mut renderer = ViewportRenderer::new_without_gpu(WIDTH, HEIGHT);
    install_test_view_3d(&mut renderer, None, 0);
    renderer.editor_camera.frame(Vec3::ZERO, 6.0);
    node_at(&mut renderer, "hero", NODE);
    renderer.set_selection(&["hero".to_owned()]);
    renderer.set_gizmo_tool(GizmoTool::Move);
    let anchor = Rc::new(Cell::new(anchor));
    let moves = Moves::default();
    renderer.extensions.push(Box::new(Anchoring {
        anchor: Rc::clone(&anchor),
        moves: Rc::clone(&moves),
    }));
    Scene {
        renderer,
        anchor,
        moves,
    }
}

fn at(position: Vec3) -> Option<WorldViewGizmoAnchor> {
    Some(WorldViewGizmoAnchor {
        position,
        locked: [false; 3],
    })
}

impl Scene {
    fn screen(&self, position: Vec3) -> Vec2 {
        self.renderer.screen_position(position).expect("in front of the view")
    }

    /// The pixel `ALONG_PX` from `origin` along `axis` as the view draws it.
    fn along(&self, origin: Vec3, axis: Vec3) -> (f64, f64) {
        let from = self.screen(origin);
        let toward = (self.screen(origin + axis * 0.01) - from).normalize();
        let point = from + toward * ALONG_PX;
        (f64::from(point.x), f64::from(point.y))
    }

    fn part_at(&self, (x, y): (f64, f64)) -> TransformGizmoPart {
        self.renderer.gizmo_part_at(x, y)
    }

    fn moves(&self) -> Vec<(WorldViewGizmoPhase, Vec3)> {
        self.moves.borrow().clone()
    }

    fn node_position(&self) -> Option<Vec3> {
        self.renderer.selected_world_pose().map(|pose| pose.position).to_glam()
    }
}

#[test]
fn an_anchored_gizmo_sits_on_the_anchor_in_move_mode_in_place_of_the_nodes_own() {
    let mut scene = scene(None);
    let on_node = scene.along(NODE, Vec3::X);
    let on_anchor = scene.along(ANCHOR, Vec3::X);
    assert_eq!(
        scene.part_at(on_node),
        TransformGizmoPart::AxisX,
        "the node's own gizmo"
    );
    assert_eq!(scene.part_at(on_anchor), TransformGizmoPart::None);

    scene.anchor.set(at(ANCHOR));
    assert_eq!(
        scene.part_at(on_node),
        TransformGizmoPart::None,
        "the node's gizmo is gone"
    );
    assert_eq!(scene.part_at(on_anchor), TransformGizmoPart::AxisX);
    let (x, y) = on_anchor;
    assert!(
        !scene.renderer.try_begin_gizmo_drag(x, y, NodePose3D::IDENTITY),
        "the node's gizmo takes no drag while the extension holds it"
    );

    // The anchored gizmo moves whatever tool is active, and shows even in
    // the select tool, which hides the node's.
    scene.renderer.set_gizmo_tool(GizmoTool::Rotate);
    scene.renderer.set_gizmo_visible(false);
    assert_eq!(scene.part_at(on_anchor), TransformGizmoPart::AxisX);
    assert!(scene.renderer.begin_anchor_drag(x, y));
}

#[test]
fn hovering_the_anchored_gizmo_lights_the_part_under_the_pointer() {
    let mut scene = scene(at(ANCHOR));
    let (x, y) = scene.along(ANCHOR, Vec3::Y);
    assert!(scene.renderer.hover_gizmo(x, y));
    assert_eq!(scene.renderer.gizmo_hovered, TransformGizmoPart::AxisY);
    let (x, y) = scene.along(NODE, Vec3::Y);
    scene.renderer.hover_gizmo(x, y);
    assert_eq!(scene.renderer.gizmo_hovered, TransformGizmoPart::None);
}

#[test]
fn a_drag_of_the_anchored_gizmo_moves_its_point_and_tells_the_extension_never_the_node() {
    let mut scene = scene(at(ANCHOR));
    scene.renderer.set_snap_settings(GizmoSnapSpec {
        enabled: true,
        move_step: 1.0,
        ..GizmoSnapSpec::default()
    });
    let (x, y) = scene.along(ANCHOR, Vec3::X);
    assert!(scene.renderer.begin_anchor_drag(x, y));
    assert_eq!(scene.renderer.gizmo_active, TransformGizmoPart::AxisX);
    assert!(scene.moves().is_empty(), "a press moves nothing");

    let (x, y) = scene.along(ANCHOR + Vec3::X, Vec3::X);
    assert_eq!(scene.renderer.anchor_drag_to(x, y), WorldViewPointerOutcome::Captured);
    let moved = ANCHOR + Vec3::X;
    assert_eq!(scene.moves(), [(WorldViewGizmoPhase::Drag, moved)]);
    assert_eq!(scene.renderer.end_anchor_drag(true), released());
    assert_eq!(scene.moves().last(), Some(&(WorldViewGizmoPhase::Release, moved)));
    assert_eq!(scene.renderer.gizmo_active, TransformGizmoPart::None);
    assert!(scene.renderer.gizmo_drag.is_none());
    assert_eq!(scene.node_position(), Some(NODE), "the node never moves");

    assert_eq!(scene.renderer.anchor_drag_to(x, y), WorldViewPointerOutcome::Ignored);
    assert_eq!(scene.renderer.end_anchor_drag(true), WorldViewPointerOutcome::Ignored);
}

#[test]
fn escape_puts_the_anchored_gizmo_back_where_its_drag_began() {
    let mut scene = scene(at(ANCHOR));
    let (x, y) = scene.along(ANCHOR, Vec3::X);
    assert!(scene.renderer.begin_anchor_drag(x, y));
    let (x, y) = scene.along(ANCHOR + Vec3::X * 2.0, Vec3::X);
    scene.renderer.anchor_drag_to(x, y);
    assert_ne!(scene.anchor.get().unwrap().position, ANCHOR);
    assert_eq!(scene.renderer.end_anchor_drag(false), WorldViewPointerOutcome::Captured);
    assert_eq!(scene.moves().last(), Some(&(WorldViewGizmoPhase::Cancel, ANCHOR)));
    assert_eq!(scene.anchor.get().unwrap().position, ANCHOR);
    assert!(scene.renderer.anchor_drag.is_none());
    assert!(scene.renderer.gizmo_drag.is_none());
}

#[test]
fn a_locked_axis_of_the_anchored_gizmo_takes_no_press_and_no_drag_moves_along_it() {
    let mut scene = scene(Some(WorldViewGizmoAnchor {
        position: ANCHOR,
        locked: [false, false, true],
    }));
    let on_z = scene.along(ANCHOR, Vec3::Z);
    assert_eq!(scene.part_at(on_z), TransformGizmoPart::None);
    assert!(!scene.renderer.begin_anchor_drag(on_z.0, on_z.1));

    // The centre handle moves the point across the screen, but not off its
    // plane.
    let centre = scene.screen(ANCHOR);
    let (x, y) = (f64::from(centre.x), f64::from(centre.y));
    assert_eq!(scene.part_at((x, y)), TransformGizmoPart::Uniform);
    assert!(scene.renderer.begin_anchor_drag(x, y));
    scene.renderer.anchor_drag_to(x + 30.0, y + 20.0);
    let (phase, moved) = scene.moves()[0];
    assert_eq!(phase, WorldViewGizmoPhase::Drag);
    assert_ne!(moved.truncate(), ANCHOR.truncate());
    assert_eq!(moved.z, ANCHOR.z);
}

#[test]
fn the_2d_view_draws_the_anchored_gizmo_at_the_anchor_in_move_mode() {
    let mut scene = scene(None);
    scene.renderer.set_gizmo_tool(GizmoTool::Rotate);
    let rect = Rect::from_min_max(Vector2::new(-8.0, -6.0), Vector2::new(8.0, 6.0));
    let camera = acacia_gizmos::GizmoCameraView::orthographic_2d(
        rect.center().to_glam(),
        rect.height(),
        Vec2::new(WIDTH as f32, HEIGHT as f32),
    );
    let pixel_at = |scene: &Scene, position: Vec3, offset: i32| {
        let mut marks = OverlayMarks::new(WIDTH, HEIGHT);
        scene.renderer.draw_2d_gizmo(&mut marks, rect);
        let mut frame = vec![0; (WIDTH * HEIGHT * 4) as usize];
        marks.paint(&mut frame, None);
        let point = camera.world_to_screen(position).unwrap();
        let (x, y) = (point.x.round() as i32, point.y.round() as i32);
        let at = ((y as u32 * WIDTH + (x + offset) as u32) * 4) as usize;
        [frame[at], frame[at + 1], frame[at + 2], frame[at + 3]]
    };
    let half = (EDITOR_GIZMO_2D_LENGTH_PX * 0.5) as i32;
    assert_eq!(
        pixel_at(&scene, NODE, 0),
        EDITOR_GIZMO_2D_ORIGIN,
        "the node's own gizmo"
    );

    scene.anchor.set(at(ANCHOR));
    assert_eq!(pixel_at(&scene, NODE, 0), [0; 4], "the node's gizmo is gone");
    assert_eq!(pixel_at(&scene, ANCHOR, 0), EDITOR_GIZMO_2D_ORIGIN);
    assert_eq!(
        pixel_at(&scene, ANCHOR, half),
        EDITOR_GIZMO_2D_X,
        "the move arrows, not the ring"
    );
}
