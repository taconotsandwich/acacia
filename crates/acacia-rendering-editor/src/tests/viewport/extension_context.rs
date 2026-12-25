use std::sync::{Arc, Mutex};

use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewGesture, WorldViewGuidePainter, WorldViewPointer,
    WorldViewPointerOutcome, WorldViewPointerPhase, WorldViewProjection,
};
use glam::Vec3;

use super::*;

/// What a probe extension saw and answers.
struct Probe {
    name: &'static str,
    answer: WorldViewPointerOutcome,
    log: Arc<Mutex<Vec<String>>>,
}

impl WorldViewExtension for Probe {
    fn sync_snapshot(
        &mut self,
        _world: &mut acacia_ecs::World,
        _entity_to_node: &std::collections::HashMap<Entity, String>,
        snapshot: &acacia_editor::state::EditorPanelSnapshot,
    ) {
        self.log
            .lock()
            .unwrap()
            .push(format!("{} synced {}", self.name, snapshot.selected_node_id));
    }

    fn pointer(&mut self, context: &WorldViewContext<'_>, pointer: WorldViewPointer) -> WorldViewPointerOutcome {
        self.log.lock().unwrap().push(format!(
            "{} {:?} {:?} in {}x{}",
            self.name, pointer.phase, pointer.position, context.info.width, context.info.height
        ));
        self.answer.clone()
    }
}

fn gesture() -> WorldViewPointerOutcome {
    WorldViewPointerOutcome::Gesture(WorldViewGesture {
        package: "probe",
        payload: Default::default(),
    })
}

fn renderer_with(answers: [(&'static str, WorldViewPointerOutcome); 2]) -> (ViewportRenderer, Arc<Mutex<Vec<String>>>) {
    let mut renderer = ViewportRenderer::new_without_gpu(32, 24);
    let log = Arc::new(Mutex::new(Vec::new()));
    for (name, answer) in answers {
        renderer.extensions.push(Box::new(Probe {
            name,
            answer,
            log: Arc::clone(&log),
        }));
    }
    (renderer, log)
}

fn press(renderer: &mut ViewportRenderer) -> WorldViewPointerOutcome {
    renderer.extension_pointer(WorldViewPointer {
        phase: WorldViewPointerPhase::Press,
        position: [3.0, 4.0],
    })
}

#[test]
fn a_pointer_goes_to_each_extension_in_order_until_one_takes_it() {
    let before = ViewportRenderer::new_without_gpu(32, 24).extensions.len();
    let (mut renderer, log) = renderer_with([("first", gesture()), ("second", WorldViewPointerOutcome::Captured)]);
    assert_eq!(press(&mut renderer), gesture());
    assert_eq!(*log.lock().unwrap(), ["first Press [3.0, 4.0] in 32x24"]);
    assert_eq!(renderer.extensions.len(), before + 2, "the extensions are put back");
}

#[test]
fn a_pointer_no_extension_takes_is_ignored_after_every_extension_saw_it() {
    let (mut renderer, log) = renderer_with([
        ("first", WorldViewPointerOutcome::Ignored),
        ("second", WorldViewPointerOutcome::Ignored),
    ]);
    assert_eq!(press(&mut renderer), WorldViewPointerOutcome::Ignored);
    assert_eq!(
        *log.lock().unwrap(),
        ["first Press [3.0, 4.0] in 32x24", "second Press [3.0, 4.0] in 32x24"]
    );
    assert_eq!(press(&mut renderer), WorldViewPointerOutcome::Ignored);
}

#[test]
fn every_extension_reads_the_snapshot_the_host_publishes() {
    let (mut renderer, log) = renderer_with([
        ("first", WorldViewPointerOutcome::Ignored),
        ("second", WorldViewPointerOutcome::Ignored),
    ]);
    let mut snapshot = acacia_editor::session::EditorSession::new().snapshot();
    snapshot.selected_node_id = "hero".into();
    renderer.sync_extension_snapshot(&snapshot);
    assert_eq!(*log.lock().unwrap(), ["first synced hero", "second synced hero"]);
}

#[test]
fn the_3d_projection_places_a_world_point_on_the_pixel_the_camera_draws_it() {
    let renderer = ViewportRenderer::new_without_gpu(64, 48);
    let target = renderer.editor_camera.target();
    for point in [target, target + Vec3::new(0.5, 0.25, 0.0)] {
        let [x, y] = renderer.screen_point(point.to_array()).expect("in front of the camera");
        let [exact_x, exact_y] = WorldViewProjection::screen_point(&renderer, point).expect("in front of the camera");
        assert!((exact_x - x as f32).abs() <= 0.5 && (exact_y - y as f32).abs() <= 0.5);
    }
    let [x, y] = WorldViewProjection::screen_point(&renderer, target).unwrap();
    assert!(
        (x - 32.0).abs() <= 1.0 && (y - 24.0).abs() <= 1.0,
        "the look-at target is at the middle"
    );
}

#[test]
fn the_guide_painter_draws_screen_lines_discs_and_rings_as_overlay_marks() {
    let renderer = ViewportRenderer::new_without_gpu(16, 16);
    let mut marks = OverlayMarks::new(16, 16);
    let camera = renderer.gizmo_camera_view();
    let mut painter = super::super::extension_context::GuidePainter::new(&renderer, &mut marks, &camera);
    painter.screen_disc([4.0, 4.0], 4.0, [10, 20, 30, 255]);
    painter.screen_ring([11.0, 4.0], 6.0, 1.0, [40, 50, 60, 255]);
    painter.screen_line([2.0, 12.0], [14.0, 12.0], 2.0, [70, 80, 90, 255]);
    let mut frame = [0_u8; 16 * 16 * 4];
    marks.paint(&mut frame, None);
    let pixel = |x: usize, y: usize| frame[(y * 16 + x) * 4..(y * 16 + x) * 4 + 3].to_vec();
    assert_eq!(pixel(4, 4), [10, 20, 30]);
    assert_eq!(pixel(11, 4), [0, 0, 0], "a ring is open in the middle");
    assert_eq!(pixel(11, 1), [40, 50, 60]);
    assert_eq!(pixel(8, 11), [70, 80, 90]);
    assert_eq!(pixel(8, 8), [0, 0, 0]);
}

/// The selection one extension call saw, and which of the probe's entities
/// it took as selected.
type Seen = (Vec<String>, Vec<bool>);

/// An extension that keeps what each call sees of the selection.
struct SelectionProbe {
    entities: Vec<Entity>,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl SelectionProbe {
    fn see(&self, context: &WorldViewContext<'_>) {
        let selected = self
            .entities
            .iter()
            .map(|entity| context.is_selected(*entity))
            .collect();
        self.seen.lock().unwrap().push((context.selection.to_vec(), selected));
    }
}

impl WorldViewExtension for SelectionProbe {
    fn draw_guides(&self, context: &WorldViewContext<'_>, _painter: &mut dyn WorldViewGuidePainter) {
        self.see(context);
    }

    fn pointer(&mut self, context: &WorldViewContext<'_>, _pointer: WorldViewPointer) -> WorldViewPointerOutcome {
        self.see(context);
        WorldViewPointerOutcome::Ignored
    }
}

#[test]
fn the_extensions_see_the_whole_selection_in_selection_order() {
    let mut renderer = ViewportRenderer::new_without_gpu(32, 24);
    let node = |renderer: &mut ViewportRenderer, id: &str| {
        let entity = renderer.app.world.spawn();
        renderer.entity_to_node.insert(entity, id.to_owned());
        entity
    };
    let entities = vec![
        node(&mut renderer, "first"),
        node(&mut renderer, "active"),
        node(&mut renderer, "other"),
        renderer.app.world.spawn(),
    ];
    let seen = Arc::new(Mutex::new(Vec::new()));
    renderer.extensions.push(Box::new(SelectionProbe {
        entities,
        seen: Arc::clone(&seen),
    }));
    let selection = ["first".to_owned(), "active".to_owned()];
    renderer.set_selection(&selection);

    renderer.screen_guide_rectangles();
    press(&mut renderer);
    let expected = (selection.to_vec(), vec![true, true, false, false]);
    assert_eq!(
        *seen.lock().unwrap(),
        [expected.clone(), expected],
        "guides and pointers see the selection, the active node last"
    );
}
