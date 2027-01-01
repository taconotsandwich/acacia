//! A tween open in a session, drawn and edited through the World View
//! extension the package registers and the gesture provider that applies
//! what it hands back, as the host does.

use super::*;
use crate::motion_paths::fixture::{Fixture, motion, moving_to};
use crate::motion_paths::sampling::sample_count;
use acacia_core::engine::ToGlam;
use acacia_editor::session::{EditorCommandStatus, EditorSession};
use acacia_tween::{Ease, TweenPreview, TweenSettings};

const DURATION: f64 = 1.5;
const TO: Vec3 = Vec3::new(4.0, 2.0, 0.0);

/// The package's registered extension over a world holding the tween's node.
struct Viewport {
    world: World,
    nodes: HashMap<Entity, String>,
    hero: Entity,
    extension: Box<dyn WorldViewExtension>,
    palette: ViewportPalette,
}

impl Viewport {
    fn new(fixture: &Fixture) -> Self {
        let mut world = world();
        let hero = node(&mut world, Transform3D::default());
        let provider = acacia_editor_protocol::editor_registry()
            .entries::<WorldViewExtensionProvider>()
            .iter()
            .find(|provider| provider.package == "acacia-tweening")
            .expect("the package registers its World View extension");
        Self {
            world,
            nodes: HashMap::from([(hero, fixture.node.clone())]),
            hero,
            extension: (provider.create)(),
            palette: ViewportPalette::from_theme(),
        }
    }

    fn sync(&mut self, session: &EditorSession) {
        self.extension
            .sync_snapshot(&mut self.world, &self.nodes, &session.snapshot());
    }

    fn context(&self) -> WorldViewContext<'_> {
        context(&self.world, &self.nodes, self.palette)
    }

    fn paint(&self) -> Vec<Paint> {
        let mut painter = Recording::default();
        self.extension.draw_guides(&self.context(), &mut painter);
        painter.0
    }

    /// The path's segments, as drawn.
    fn path(&self) -> Vec<Segment> {
        lines(&self.paint())
            .into_iter()
            .filter(|line| line.width == 1.5 * SCALE as f32)
            .collect()
    }

    /// The color of the key drawn at `at`, and whether a ring marks it.
    fn key(&self, at: Vec3) -> Option<([u8; 4], bool)> {
        let paint = self.paint();
        let (_, _, color) = discs(&paint)
            .into_iter()
            .find(|disc| disc.0 == pixel(at) && disc.1 == 7.0 * SCALE as f32)?;
        let ringed = paint
            .iter()
            .any(|mark| matches!(mark, Paint::Ring { center, .. } if *center == pixel(at)));
        Some((color, ringed))
    }

    /// Send the pointer to the extension and apply the gesture it hands back
    /// through the provider its package registered: how that went, when the
    /// extension made one.
    fn pointer(
        &mut self,
        session: &mut EditorSession,
        phase: WorldViewPointerPhase,
        position: [f32; 2],
    ) -> Option<EditorCommandStatus> {
        let pointer = WorldViewPointer { phase, position };
        let outcome = self
            .extension
            .pointer(&context(&self.world, &self.nodes, self.palette), pointer);
        self.apply(session, outcome)
    }

    /// Where the extension places the view's move gizmo.
    fn anchor(&self) -> Option<Vec3> {
        self.extension
            .gizmo_anchor(&self.context())
            .map(|anchor| anchor.position)
    }

    /// Move the view's move gizmo to `position`, as the host reports a drag
    /// of it, and apply the gesture the extension hands back.
    fn gizmo(
        &mut self,
        session: &mut EditorSession,
        phase: WorldViewGizmoPhase,
        position: Vec3,
    ) -> Option<EditorCommandStatus> {
        let outcome = self
            .extension
            .gizmo_moved(&context(&self.world, &self.nodes, self.palette), phase, position);
        self.apply(session, outcome)
    }

    fn apply(&mut self, session: &mut EditorSession, outcome: WorldViewPointerOutcome) -> Option<EditorCommandStatus> {
        let WorldViewPointerOutcome::Gesture(gesture) = outcome else {
            return None;
        };
        let provider =
            acacia_editor::package::viewport_gesture(gesture.package).expect("the package applies its gestures");
        let result = (provider.apply)(session, &gesture.payload);
        self.sync(session);
        Some(result.status)
    }
}

fn context<'a>(world: &'a World, nodes: &'a HashMap<Entity, String>, palette: ViewportPalette) -> WorldViewContext<'a> {
    WorldViewContext {
        world,
        info: WorldViewInfo {
            width: 400,
            height: 400,
            scale_factor: SCALE,
            surface: WorldViewSurface::Editor,
            view_mode: ViewportViewMode::D3,
            navigation_overlay_visible: false,
            palette,
        },
        selection: &[],
        entity_to_node: nodes,
        projection: &Flat,
    }
}

/// The world positions the tween's own evaluation puts its node at, seeked
/// at `sample_count` evenly spaced times.
fn evaluated(fixture: &Fixture, viewport: &mut Viewport) -> Vec<Vec3> {
    let view = motion(&fixture.session);
    let clip = view.clip().unwrap();
    let hero = viewport.hero;
    let bindings = resolve_bindings(&viewport.world, &view.bindings, |node| {
        (node == fixture.node).then_some(hero)
    })
    .unwrap();
    let count = sample_count(clip.duration());
    let mut preview = TweenPreview::begin(&mut viewport.world, &clip, &bindings).unwrap();
    let points = (0..count)
        .map(|index| {
            preview
                .seek(clip.duration() * index as f64 / (count - 1) as f64)
                .unwrap();
            let world = preview.world_mut();
            world.propagate_transforms_3d();
            world
                .get_component::<WorldTransform3D>(hero)
                .unwrap()
                .position()
                .to_glam()
        })
        .collect();
    preview.restore().unwrap();
    drop(preview);
    viewport.world.propagate_transforms_3d();
    points
}

fn joined(points: &[Vec3]) -> Vec<([f32; 2], [f32; 2])> {
    points.windows(2).map(|pair| (pixel(pair[0]), pixel(pair[1]))).collect()
}

fn ends(path: &[Segment]) -> Vec<([f32; 2], [f32; 2])> {
    path.iter().map(|line| (line.from, line.to)).collect()
}

#[test]
fn tween_path_samples_equal_the_tweens_evaluation_and_a_gizmo_drag_on_a_key_edits_that_key() {
    let settings = TweenSettings {
        ease: Ease::InOutQuad,
        ..Default::default()
    };
    let mut fixture = moving_to(TO, DURATION, settings);
    let mut viewport = Viewport::new(&fixture);
    viewport.sync(&fixture.session);

    // The path joins the tween's own evaluation, 64 samples a second.
    let expected = evaluated(&fixture, &mut viewport);
    assert_eq!(expected.len(), 96);
    assert_eq!((expected[0], expected[95]), (Vec3::ZERO, TO));
    assert_ne!(expected[24], TO * (24.0 / 95.0), "the path follows the ease");
    let path = viewport.path();
    assert_eq!(ends(&path), joined(&expected));

    // The Timeline opens on the tween's track: its path is accent, and its
    // key a plain `--text` disc.
    let key = motion(&fixture.session).keys[0].clone();
    let selection = fixture.session.snapshot().timeline_selection;
    assert_eq!((&selection.track, selection.clip.as_str()), (&key.track, ""));
    let accent = rgba_u8(viewport.palette.accent);
    assert!(path.iter().all(|line| line.color == accent));
    assert_eq!(viewport.key(TO), Some((rgba_u8(viewport.palette.text), false)));

    // A click on the key selects its clip in the Timeline, and the key turns
    // accent with a ring and takes the view's move gizmo.
    assert_eq!(viewport.anchor(), None);
    let session = &mut fixture.session;
    // Selecting changes no document: the session reports it as a no-op.
    let selected = viewport.pointer(session, WorldViewPointerPhase::Press, pixel(TO));
    assert_eq!(selected, Some(EditorCommandStatus::NoOp));
    assert_eq!(
        viewport.pointer(session, WorldViewPointerPhase::Release, pixel(TO)),
        None
    );
    let selection = fixture.session.snapshot().timeline_selection;
    assert_eq!((selection.track, selection.clip), (key.track, key.clip));
    assert_eq!(viewport.key(TO), Some((accent, true)));
    assert_eq!(viewport.anchor(), Some(TO));

    // A drag of the gizmo along x moves the key there, through the tween
    // edit path.
    let before = std::fs::read(&fixture.file).unwrap();
    let moved = TO + Vec3::new(2.0, 0.0, 0.0);
    let session = &mut fixture.session;
    assert_eq!(viewport.gizmo(session, WorldViewGizmoPhase::Drag, moved), None);
    assert_eq!(viewport.anchor(), Some(moved));
    let edited = viewport.gizmo(session, WorldViewGizmoPhase::Release, moved);
    assert_eq!(edited, Some(EditorCommandStatus::Succeeded));
    assert_eq!(motion(&fixture.session).keys[0].value, moved.to_array());
    assert_ne!(std::fs::read(&fixture.file).unwrap(), before);
    let path = viewport.path();
    assert_eq!(ends(&path), joined(&evaluated(&fixture, &mut viewport)));
    assert_eq!(path.last().unwrap().to, pixel(moved));

    // Undo puts the key, the file and the path back.
    let undone = fixture.session.undo();
    assert!(undone.is_success(), "{}", undone.message);
    viewport.sync(&fixture.session);
    assert_eq!(motion(&fixture.session).keys[0].value, TO.to_array());
    assert_eq!(std::fs::read(&fixture.file).unwrap(), before);
    assert_eq!(ends(&viewport.path()), joined(&expected));
}
