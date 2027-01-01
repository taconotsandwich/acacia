//! Red-first regression suite for second-review findings 5 through 12 (`7b`
//! included): FFD gizmo deltas, rig/asset matching, asset-type opening,
//! explicit node targeting, draft text preservation across `on_update`, Close
//! Tool persistence, window close teardown, revision-gated polling, and
//! subtractive weight painting.

use acacia_core::{Entity, Vector2};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use acacia_animation2d::skeleton::{ResolvedAttachment2D, VertexVertices2D};
use acacia_ecs::{Transform2D, World, WorldTransform2D};
use acacia_editor::host::EditorHost;
use acacia_editor::project::{EditorProjectError, create_unimported_project_asset, import_project_asset};
use acacia_editor::session::EditorSession;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewGizmoPhase, WorldViewInfo, WorldViewPointer,
    WorldViewPointerOutcome, WorldViewPointerPhase, WorldViewProjection, WorldViewSurface,
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_editor_rs::native::{EditorDomOp, HostRequest, PresentationOperation, PresentationUIEvent};
use acacia_editor_rs::{CodeLoadReason, DeclaredEditorWindow, LinkedEditorSession, LinkedEditors, Value, json};
use acacia_editor_theme::viewport::ViewportPalette;
use acacia_ui_api::{
    UIActionCommand, UIActionId, UIActionModifiers, UIActionPayloadData, UIBindingId, UICommandError, UIDispatchPhase,
    UIEvent, UIEventId, UIEventKey, UIEventPhase, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId,
    UIPointerType, UIPropertyId, UIValue, engine, event_codec,
};
use glam::{Vec2, Vec3};

use crate::authoring::gestures::apply_viewport_gesture;
use crate::authoring::imported::read_imported_skin_2d;
use crate::overlay_state::SkeletonViewportOverlayState2D;
use crate::routes::api;
use crate::window::SkeletonAuthoringWindow2D;
use crate::world_view::SkeletonPicking2D;

const PLUGIN: &str = env!("CARGO_CRATE_NAME");
pub(super) const WINDOW_ID: &str = <SkeletonAuthoringWindow2D as DeclaredEditorWindow>::ID;
const MENU_OPEN: &str = "menu:Window/2D Skeleton Authoring";

struct WideProj2D;

impl WorldViewProjection for WideProj2D {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        Some([-200.0, -200.0, 800.0, 800.0])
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
        Some([(world.x + 200.0) * 0.5, (800.0 - world.y) * 0.5])
    }
}

fn make_ctx<'a>(
    world: &'a World,
    selection: &'a [String],
    entity_to_node: &'a HashMap<Entity, String>,
    proj: &'a dyn WorldViewProjection,
) -> WorldViewContext<'a> {
    WorldViewContext {
        world,
        info: WorldViewInfo {
            width: 500,
            height: 500,
            scale_factor: 1.0,
            surface: WorldViewSurface::Editor,
            view_mode: ViewportViewMode::D2,
            navigation_overlay_visible: false,
            palette: ViewportPalette::from_theme(),
        },
        selection,
        entity_to_node,
        projection: proj,
    }
}

#[derive(Default)]
struct DomSpy {
    elements: Vec<String>,
    bindings: BTreeMap<UIBindingId, UIValue>,
}

impl DomSpy {
    fn answer(&mut self, op: PresentationOperation) -> Result<Value, String> {
        match op {
            PresentationOperation::DocumentInstance => Ok(json!(1_u64)),
            PresentationOperation::Root => Ok(json!((1_u64 << 32) | 1)),
            PresentationOperation::GetElement { element } => {
                let valid = usize::try_from(element as u32)
                    .ok()
                    .and_then(|s| s.checked_sub(1))
                    .is_some_and(|i| i < self.elements.len());
                Ok(json!(valid))
            }
            PresentationOperation::GetElementById { id } => {
                let idx = match self.elements.iter().position(|e| *e == id) {
                    Some(i) => i,
                    None => {
                        self.elements.push(id);
                        self.elements.len() - 1
                    }
                };
                Ok(json!((1_u64 << 32) | (idx as u64 + 1)))
            }
            PresentationOperation::ResolveState { .. } => Ok(json!(1_u32)),
            PresentationOperation::Apply { op } => {
                match op {
                    EditorDomOp::SetBinding { binding, value, .. } => {
                        self.bindings.insert(binding, value);
                    }
                    EditorDomOp::ApplyBindings { writes, .. } => {
                        for w in writes {
                            self.bindings.insert(w.binding, w.value);
                        }
                    }
                    _ => {}
                }
                Ok(json!(Ok::<(), UICommandError>(())))
            }
            PresentationOperation::TakeEvents => Ok(json!([])),
        }
    }
}

#[derive(Default, Clone, Debug)]
pub(super) struct HostCallStats {
    pub(super) poll_bake_calls: usize,
    pub(super) full_inspect_calls: usize,
}

pub(super) struct WindowHarness {
    _temp: tempfile::TempDir,
    project_root: PathBuf,
    pub(super) session: Rc<RefCell<EditorSession>>,
    linked: LinkedEditorSession,
    dom: Rc<RefCell<DomSpy>>,
    events: Rc<RefCell<Vec<PresentationUIEvent>>>,
    pub(super) stats: Rc<RefCell<HostCallStats>>,
    now_ms: Cell<f64>,
}

pub(super) fn tiny_png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([220, 180, 100, 255]));
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

impl WindowHarness {
    pub(super) fn with_files(files: &[(&str, Vec<u8>)]) -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project_root = temp.path().join("project");
        std::fs::create_dir_all(&project_root).unwrap();
        std::fs::write(
            project_root.join("test-project.acaprj"),
            "[engine.packages]\nenabled = [\"acacia-animation2d\"]\n",
        )
        .unwrap();
        let mut session = EditorSession::open_project(&project_root, None).unwrap().0;
        session
            .edit_context()
            .project::<(), EditorProjectError>(|svc, state| {
                for (path, bytes) in files {
                    create_unimported_project_asset(svc, state, path, bytes)?;
                }
                for (path, _) in files {
                    import_project_asset(svc, state, path, true)?;
                }
                Ok(())
            })
            .unwrap();

        let session_rc = Rc::new(RefCell::new(session));
        let dom = Rc::new(RefCell::new(DomSpy::default()));
        let events = Rc::new(RefCell::new(Vec::new()));
        let stats = Rc::new(RefCell::new(HostCallStats::default()));
        let (sess_c, dom_c, ev_c, stats_c) = (
            Rc::clone(&session_rc),
            Rc::clone(&dom),
            Rc::clone(&events),
            Rc::clone(&stats),
        );
        let tokens = Cell::new(1_u64 << 62);
        let host = Box::new(move |request| match request {
            HostRequest::Editor { api, arguments } => {
                let is_poll = api == api::EDITOR_SESSION_ANIMATION2D_POLL_SPRITE_MESH_BAKE;
                let is_inspect = api == api::EDITOR_SESSION_ANIMATION2D_INSPECT_AUTHORING_STATE;
                let mut req = EditorHostRequest::new(api);
                if let Some(obj) = arguments.as_object() {
                    for (k, v) in obj {
                        req.arguments.insert(k.clone(), EditorHostValue::from_json(v.clone()));
                    }
                }
                let resp = EditorHost.dispatch(&mut sess_c.borrow_mut(), req);
                if is_poll {
                    stats_c.borrow_mut().poll_bake_calls += 1;
                }
                if let Some(err) = resp.error {
                    Err(err)
                } else {
                    let val = resp
                        .value
                        .map_or_else(|| json!({ "status": "ok" }), |v| serde_json::to_value(v).unwrap());
                    if is_inspect && val.get("bones").and_then(Value::as_array).is_some() {
                        stats_c.borrow_mut().full_inspect_calls += 1;
                    }
                    Ok(val)
                }
            }
            HostRequest::ClaimToken => Ok(json!(tokens.replace(tokens.get() + 1))),
            HostRequest::Presentation {
                operation: PresentationOperation::TakeEvents,
                ..
            } => Ok(json!(std::mem::take(&mut *ev_c.borrow_mut()))),
            HostRequest::Presentation { operation, .. } => {
                dom_c
                    .borrow_mut()
                    .answer(operation)
                    .map_err(|message| acacia_editor_protocol::EditorHostError {
                        kind: acacia_editor_protocol::EditorHostErrorKind::State,
                        message,
                    })
            }
        });

        let linked = LinkedEditorSession::default();
        let failures = linked
            .initialize(
                &BTreeSet::from([PLUGIN.to_owned()]),
                Some(&project_root),
                &Value::Null,
                CodeLoadReason::Initial,
                host,
            )
            .unwrap();
        assert_eq!(failures, json!([]));

        Self {
            _temp: temp,
            project_root,
            session: session_rc,
            linked,
            dom,
            events,
            stats,
            now_ms: Cell::new(0.0),
        }
    }

    pub(super) fn asset_id(&self, path: &str) -> String {
        self.session
            .borrow()
            .snapshot()
            .assets
            .iter()
            .find(|a| a.path == path)
            .unwrap_or_else(|| panic!("missing asset '{path}'"))
            .id
            .clone()
    }

    pub(super) fn call(&self, op: &str, args: Value) -> Value {
        self.linked
            .call(op, &args)
            .unwrap_or_else(|err| panic!("{op} failed: {err}"))
    }

    pub(super) fn open_from_menu(&self) {
        let out = self.call("command", json!(MENU_OPEN));
        assert!(out["error"].is_null(), "menu open failed: {out}");
        self.call("windowVisibility", json!([WINDOW_ID]));
        self.call("windowPresent", json!({ WINDOW_ID: 1 }));
        self.tick_update(100.0);
    }

    pub(super) fn tick_update(&self, delta_ms: f64) {
        self.now_ms.set(self.now_ms.get() + delta_ms);
        let _ = self.call("windowUpdate", json!(self.now_ms.get()));
    }

    fn reset_stats(&self) {
        *self.stats.borrow_mut() = HostCallStats::default();
    }

    fn push_event(&self, id: &str, key: UIEventKey, payload: &UIActionPayloadData) {
        let entity = UIEvent::new("", false, false).target();
        let init = engine::UIActionEventInit {
            canvas: entity,
            frame: 1,
            sequence: 1,
            window: acacia_core::engine::window_id_from_raw(1),
            target: entity,
            current_target: entity,
            dispatch_phase: UIDispatchPhase::Target,
            key,
            modifiers: UIActionModifiers::NONE,
            authored_id: id.to_owned(),
            collection_view: None,
            collection_key: None,
            payload,
        };
        let event = engine::event_from_action(init).unwrap();
        self.events.borrow_mut().push(PresentationUIEvent {
            frame: 1,
            sequence: 1,
            wire: event_codec::encode_ui_event(&event).unwrap(),
        });
    }

    fn flush_and_tick(&self, context: &str) {
        self.call("windowPresent", json!({ WINDOW_ID: 1 }));
        let snap = self.call("windowSnapshot", Value::Null);
        assert_eq!(snap["failures"], json!([]), "{context} failed: {snap}");
        self.tick_update(100.0);
    }

    pub(super) fn click(&self, id: &str) {
        let facts = UIPointerFacts {
            pointer: UIPointerId::new(1),
            pointer_type: UIPointerType::Mouse,
            button: UIPointerButton::Primary,
            buttons: UIPointerButtons::NONE,
            window_x: 0.0,
            window_y: 0.0,
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: 0.0,
            click_count: 1,
        };
        self.push_event(
            id,
            UIEventId::Click.at(UIEventPhase::End),
            &UIActionPayloadData::Pointer(facts),
        );
        self.flush_and_tick(&format!("click '{id}'"));
    }

    pub(super) fn command(&self, id: &str) {
        self.push_event(
            id,
            UIEventId::Command.at(UIEventPhase::End),
            &UIActionPayloadData::Command(UIActionCommand {
                action: UIActionId::from_name(id),
                argument: None,
            }),
        );
        self.flush_and_tick(&format!("command '{id}'"));
    }

    pub(super) fn type_text(&self, id: &str, text: &str) {
        self.push_event(
            id,
            UIEventKey::input(UIPropertyId::TEXT),
            &UIActionPayloadData::Value(UIValue::Text(text.to_owned())),
        );
        self.flush_and_tick(&format!("type '{text}' into '{id}'"));
    }

    pub(super) fn pointer_drag(&self, id: &str, from: [f32; 2], to: [f32; 2]) {
        for (event_id, phase, [x, y], buttons) in [
            (UIEventId::Press, UIEventPhase::Start, from, UIPointerButtons::PRIMARY),
            (UIEventId::Hover, UIEventPhase::Update, to, UIPointerButtons::PRIMARY),
            (UIEventId::Press, UIEventPhase::End, to, UIPointerButtons::NONE),
        ] {
            let facts = UIPointerFacts {
                pointer: UIPointerId::new(1),
                pointer_type: UIPointerType::Mouse,
                button: UIPointerButton::Primary,
                buttons,
                window_x: x,
                window_y: y,
                delta_x: 0.0,
                delta_y: 0.0,
                pressure: 1.0,
                click_count: 1,
            };
            self.push_event(id, event_id.at(phase), &UIActionPayloadData::Pointer(facts));
            self.flush_and_tick(&format!("drag '{id}'"));
        }
    }

    pub(super) fn binding_text(&self, name: &str) -> String {
        self.dom
            .borrow()
            .bindings
            .get(&UIBindingId::from_name(name))
            .and_then(|v| match v {
                UIValue::Text(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub(super) fn binding_number(&self, name: &str) -> Option<f64> {
        self.dom
            .borrow()
            .bindings
            .get(&UIBindingId::from_name(name))
            .and_then(|v| match v {
                UIValue::Number(n) => Some(*n),
                _ => None,
            })
    }

    pub(super) fn project_path(&self) -> &Path {
        &self.project_root
    }
}

pub(super) fn hero_skel_toml(name: &str) -> String {
    format!(
        "\
type = \"acacia.animation2d.skeleton2d\"
schema = \"acacia.skeleton_2d\"
version = 0
name = \"{name}\"

[[bones]]
name = \"root\"
length = 10.0

[[bones]]
name = \"arm\"
parent = 0
length = 10.0
[bones.setup]
position = [10.0, 0.0]

[[slots]]
name = \"arm_slot\"
bone = 1
attachment = \"blade\"
"
    )
}

pub(super) fn hero_skin_toml(name: &str, skel_path: &str) -> String {
    format!(
        "\
type = \"acacia.animation2d.skin2d\"
schema = \"acacia.skin_2d\"
version = 0
name = \"{name}\"
skeleton = \"project://{skel_path}\"

[[entries]]
slot = 0
name = \"blade\"
[entries.attachment]
kind = \"mesh\"
sprite = \"project://assets/blade.png\"
uvs = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]
indices = [0, 1, 2]
hull_vertex_count = 3
[entries.attachment.vertices]
kind = \"local\"
points = [[4.0, 0.0], [12.0, 0.0], [4.0, 6.0]]
"
    )
}

#[test]
fn point5_ffd_move_gizmo_with_existing_offset_and_posed_bone_does_not_double_count() {
    let skel = hero_skel_toml("hero");
    let skin = hero_skin_toml("warrior", "assets/rigs/hero.acaciadata");
    let clip = format!(
        "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"posed_ffd\"
skeleton = \"project://assets/rigs/hero.acaciadata\"
duration = 1.0

[[timelines]]
kind = \"bone_rotate\"
bone = 1
[[timelines.keys]]
time = 0.0
values = [0.0]
[[timelines.keys]]
time = 1.0
values = [{FRAC_PI_2}]

[[timelines]]
kind = \"deform\"
slot = 0
skin = \"warrior\"
attachment = \"blade\"
vertex_count = 3
[[timelines.keys]]
time = 0.5
offset = 0
deltas = [[3.0, 5.0]]
"
    );
    let png = tiny_png();
    let harness = WindowHarness::with_files(&[
        ("assets/blade.png", png),
        ("assets/rigs/hero.acaciadata", skel.into_bytes()),
        ("assets/skins/warrior.acaciadata", skin.into_bytes()),
        ("assets/clips/posed_ffd.acaciadata", clip.as_bytes().to_vec()),
    ]);
    harness.open_from_menu();
    harness.type_text("tool-key-time", "0.5");
    harness.click("tool-mode-ffd");

    let before_disk =
        std::fs::read_to_string(harness.project_path().join("assets/clips/posed_ffd.acaciadata")).unwrap();
    let snap = harness.session.borrow_mut().snapshot();

    let mut world = World::new();
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let entity = world.spawn();
    world.add_component(entity, Transform2D::identity());
    world.propagate_transforms_2d();
    let mut entity_to_node = HashMap::new();
    entity_to_node.insert(entity, "hero_node".to_owned());
    let selection = ["hero_node".to_owned()];
    let proj = WideProj2D;

    let mut picking = SkeletonPicking2D::new();
    picking.sync_snapshot(&mut world, &entity_to_node, &snap);
    let ctx = make_ctx(&world, &selection, &entity_to_node, &proj);
    let anchor = picking.gizmo_anchor(&ctx).expect("FFD gizmo anchor").position;

    if let WorldViewPointerOutcome::Gesture(gesture) = picking.gizmo_moved(&ctx, WorldViewGizmoPhase::Release, anchor) {
        let _ = apply_viewport_gesture(&mut harness.session.borrow_mut(), &gesture.payload);
    }
    let after_stationary =
        std::fs::read_to_string(harness.project_path().join("assets/clips/posed_ffd.acaciadata")).unwrap();
    assert_eq!(
        after_stationary, before_disk,
        "releasing FFD gizmo without moving must leave existing deform and posed bone unchanged"
    );

    let world_move = Vec2::new(4.0, -2.0);
    let moved_target = anchor + Vec3::new(world_move.x, world_move.y, 0.0);
    let WorldViewPointerOutcome::Gesture(moved_gesture) =
        picking.gizmo_moved(&ctx, WorldViewGizmoPhase::Release, moved_target)
    else {
        panic!("expected FFD gizmo move gesture");
    };
    assert!(apply_viewport_gesture(&mut harness.session.borrow_mut(), &moved_gesture.payload).is_success());

    let snap2 = harness.session.borrow_mut().snapshot();
    picking.sync_snapshot(&mut world, &entity_to_node, &snap2);
    let ctx2 = make_ctx(&world, &selection, &entity_to_node, &proj);
    let anchor2 = picking.gizmo_anchor(&ctx2).expect("updated FFD gizmo anchor").position;
    assert!(
        (anchor2.truncate() - (anchor.truncate() + world_move)).length() < 1e-2,
        "moving FFD gizmo by {world_move:?} must shift anchor without double-counting, got {:?}",
        anchor2.truncate() - anchor.truncate()
    );
}

#[test]
fn point6_selecting_skeleton_b_only_picks_matching_skin_and_clip_or_leaves_empty() {
    let skel_a = hero_skel_toml("rig_a");
    let skel_b = hero_skel_toml("rig_b");
    let skin_a = hero_skin_toml("skin_a", "assets/rigs/rig_a.acaciadata");
    let clip_a = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"clip_a\"
skeleton = \"project://assets/rigs/rig_a.acaciadata\"
duration = 1.0
";
    let png = tiny_png();
    let harness = WindowHarness::with_files(&[
        ("assets/blade.png", png),
        ("assets/rigs/rig_a.acaciadata", skel_a.into_bytes()),
        ("assets/skins/skin_a.acaciadata", skin_a.into_bytes()),
        ("assets/clips/clip_a.acaciadata", clip_a.as_bytes().to_vec()),
        ("assets/rigs/rig_b.acaciadata", skel_b.into_bytes()),
    ]);
    let skel_b_id = harness.asset_id("assets/rigs/rig_b.acaciadata");

    harness.open_from_menu();
    harness.type_text("tool-skeleton", &skel_b_id);
    harness.click("tool-apply");

    assert_eq!(harness.binding_text("tool-skeleton"), skel_b_id);
    assert_eq!(
        harness.binding_text("tool-skin"),
        "",
        "skeleton B has no skin; window must not keep or auto-pick skeleton A's skin"
    );
    assert_eq!(
        harness.binding_text("tool-clip"),
        "",
        "skeleton B has no clip; window must not keep or auto-pick skeleton A's clip"
    );
}

#[test]
fn point7_on_asset_opened_uses_asset_type_instead_of_path_substrings() {
    let skel = hero_skel_toml("wolf");
    let clip = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"howl\"
skeleton = \"project://assets/animals/skeleton.acaciadata\"
duration = 1.0
";
    let harness = WindowHarness::with_files(&[
        ("assets/animals/skeleton.acaciadata", skel.into_bytes()),
        ("assets/skin_motions/howl.acaciadata", clip.as_bytes().to_vec()),
    ]);
    let skel_id = harness.asset_id("assets/animals/skeleton.acaciadata");
    let clip_id = harness.asset_id("assets/skin_motions/howl.acaciadata");

    harness.open_from_menu();
    harness.call(
        "windowAssetOpened",
        json!({
            "id": WINDOW_ID,
            "asset": skel_id,
            "path": "assets/animals/skeleton.acaciadata",
        }),
    );
    assert_eq!(
        harness.binding_text("tool-skeleton"),
        skel_id,
        "Skeleton2D under assets/animals/ must open as skeleton, not clip"
    );
    assert_ne!(harness.binding_text("tool-clip"), skel_id);

    harness.call(
        "windowAssetOpened",
        json!({
            "id": WINDOW_ID,
            "asset": clip_id,
            "path": "assets/skin_motions/howl.acaciadata",
        }),
    );
    assert_eq!(
        harness.binding_text("tool-clip"),
        clip_id,
        "AnimationClip2D under assets/skin_motions/ must open as clip, not skin"
    );
    assert_ne!(harness.binding_text("tool-skin"), clip_id);
}

#[test]
fn point7b_typed_node_in_window_drives_strokes_and_ffd_gizmo_when_two_nodes_share_rig() {
    let skel = hero_skel_toml("shared_rig");
    let skin = hero_skin_toml("shared_skin", "assets/rigs/shared.acaciadata");
    let png = tiny_png();
    let harness = WindowHarness::with_files(&[
        ("assets/blade.png", png),
        ("assets/rigs/shared.acaciadata", skel.into_bytes()),
        ("assets/skins/shared.acaciadata", skin.into_bytes()),
    ]);
    let skin_id = harness.asset_id("assets/skins/shared.acaciadata");

    harness.open_from_menu();
    harness.type_text("tool-node", "char_b");
    harness.type_text("tool-bone", "0");
    harness.type_text("tool-slot", "0");
    harness.type_text("tool-attachment", "blade");
    harness.type_text("tool-brush-radius", "20.0");
    harness.type_text("tool-brush-strength", "1.0");
    harness.click("tool-mode-weight");

    let snap = harness.session.borrow_mut().snapshot();
    let mut world = World::new();
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let ent_a = world.spawn();
    world.add_component(ent_a, Transform2D::identity());
    let ent_b = world.spawn();
    world.add_component(
        ent_b,
        Transform2D::identity().with_local_position(Vector2::new(500.0, 300.0)),
    );
    world.propagate_transforms_2d();

    let mut entity_to_node = HashMap::new();
    entity_to_node.insert(ent_a, "char_a".to_owned());
    entity_to_node.insert(ent_b, "char_b".to_owned());
    let selection = ["char_a".to_owned(), "char_b".to_owned()];
    let proj = WideProj2D;

    let mut picking = SkeletonPicking2D::new();
    picking.sync_snapshot(&mut world, &entity_to_node, &snap);
    let ctx = make_ctx(&world, &selection, &entity_to_node, &proj);

    let screen_pt = proj.screen_point(Vec3::new(514.0, 300.0, 0.0)).unwrap();
    assert_eq!(
        picking.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: screen_pt,
            }
        ),
        WorldViewPointerOutcome::Captured
    );
    let WorldViewPointerOutcome::Gesture(gesture) = picking.pointer(
        &ctx,
        WorldViewPointer {
            phase: WorldViewPointerPhase::Release,
            position: screen_pt,
        },
    ) else {
        panic!("expected weight stroke gesture");
    };
    let commit = apply_viewport_gesture(&mut harness.session.borrow_mut(), &gesture.payload);
    assert!(commit.is_success(), "{commit:?}");

    let sess = harness.session.borrow();
    let svc = sess.project_import_service().unwrap();
    let imported = read_imported_skin_2d(&svc, sess.editor_state(), skin_id.parse().unwrap()).unwrap();
    let entry = &acacia_animation2d::engine::skin_entries(&imported)[0];
    let ResolvedAttachment2D::Mesh {
        vertices: VertexVertices2D::Weighted { influences, .. },
        ..
    } = &entry.attachment
    else {
        panic!("expected weighted mesh after painting on char_b");
    };
    assert!(
        influences
            .vertex(0)
            .unwrap()
            .iter()
            .any(|inf| inf.joint == 0 && inf.weight > 0.1),
        "painting at char_b's world vertex must paint bone 0 weight using typed tool-node"
    );
}

#[test]
fn point8_on_update_ticks_preserve_unapplied_text_fields_until_apply() {
    let skel = hero_skel_toml("hero");
    let harness = WindowHarness::with_files(&[("assets/rigs/hero.acaciadata", skel.into_bytes())]);
    harness.open_from_menu();

    harness.type_text("tool-bone", "1");
    harness.type_text("tool-node", "player_2");
    for _ in 0..5 {
        harness.tick_update(100.0);
    }
    assert_eq!(
        harness.binding_text("tool-bone"),
        "1",
        "on_update must not overwrite unapplied user text in #tool-bone"
    );
    assert_eq!(
        harness.binding_text("tool-node"),
        "player_2",
        "on_update must not overwrite unapplied user text in #tool-node"
    );

    harness.click("tool-apply");
    let snap = harness.session.borrow_mut().snapshot();
    let overlay = snap.extensions.get::<SkeletonViewportOverlayState2D>().unwrap();
    assert_eq!(overlay.selected_bone, Some(1));
}

#[test]
fn point9_close_tool_stays_closed_across_subsequent_on_update_ticks() {
    let skel = hero_skel_toml("hero");
    let harness = WindowHarness::with_files(&[("assets/rigs/hero.acaciadata", skel.into_bytes())]);
    harness.open_from_menu();
    harness.click("tool-mode-bone");
    assert!(
        harness
            .session
            .borrow_mut()
            .snapshot()
            .extensions
            .get::<SkeletonViewportOverlayState2D>()
            .is_some()
    );

    harness.click("tool-close");
    for _ in 0..5 {
        harness.tick_update(100.0);
    }
    assert!(
        harness
            .session
            .borrow_mut()
            .snapshot()
            .extensions
            .get::<SkeletonViewportOverlayState2D>()
            .is_none(),
        "Close Tool must stay closed across subsequent 100ms on_update ticks"
    );
}

#[test]
fn point10_closing_or_disabling_window_closes_active_authoring_tool() {
    let skel = hero_skel_toml("hero");
    let skin = hero_skin_toml("warrior", "assets/rigs/hero.acaciadata");
    let png = tiny_png();
    let harness = WindowHarness::with_files(&[
        ("assets/blade.png", png),
        ("assets/rigs/hero.acaciadata", skel.into_bytes()),
        ("assets/skins/warrior.acaciadata", skin.into_bytes()),
    ]);
    harness.open_from_menu();
    harness.click("tool-mode-weight");
    assert!(
        harness
            .session
            .borrow_mut()
            .snapshot()
            .extensions
            .get::<SkeletonViewportOverlayState2D>()
            .is_some()
    );

    harness.call("windowClose", json!(WINDOW_ID));
    let closed_snap = harness.session.borrow_mut().snapshot();
    assert!(
        closed_snap.extensions.get::<SkeletonViewportOverlayState2D>().is_none(),
        "closing SkeletonAuthoringWindow2D must close the active authoring tool"
    );
}

#[test]
fn point11_idle_on_update_does_not_poll_bake_or_rebuild_full_inspection_json() {
    let skel = hero_skel_toml("hero");
    let harness = WindowHarness::with_files(&[("assets/rigs/hero.acaciadata", skel.into_bytes())]);
    harness.open_from_menu();
    harness.reset_stats();

    for _ in 0..10 {
        harness.tick_update(100.0);
    }
    let recorded = harness.stats.borrow().clone();
    assert_eq!(
        recorded.poll_bake_calls, 0,
        "idle on_update must not call PollSpriteMeshBake while no bake is running"
    );
    assert_eq!(
        recorded.full_inspect_calls, 0,
        "idle on_update must not rebuild full inspection JSON when session revision is unchanged"
    );
}

#[test]
fn point12_negative_brush_strength_in_window_removes_bone_weight() {
    let skel = hero_skel_toml("hero");
    let skin = hero_skin_toml("warrior", "assets/rigs/hero.acaciadata");
    let png = tiny_png();
    let harness = WindowHarness::with_files(&[
        ("assets/blade.png", png),
        ("assets/rigs/hero.acaciadata", skel.into_bytes()),
        ("assets/skins/warrior.acaciadata", skin.into_bytes()),
    ]);
    let skin_id = harness.asset_id("assets/skins/warrior.acaciadata");

    harness.open_from_menu();
    harness.type_text("tool-bone", "0");
    harness.type_text("tool-slot", "0");
    harness.type_text("tool-attachment", "blade");
    harness.type_text("tool-brush-radius", "25.0");
    harness.type_text("tool-brush-strength", "0.5");
    harness.click("tool-mode-weight");

    let mut world = World::new();
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let entity = world.spawn();
    world.add_component(entity, Transform2D::identity());
    world.propagate_transforms_2d();
    let mut entity_to_node = HashMap::new();
    entity_to_node.insert(entity, "hero_node".to_owned());
    let selection = ["hero_node".to_owned()];
    let proj = WideProj2D;
    let screen_pt = proj.screen_point(Vec3::new(14.0, 0.0, 0.0)).unwrap();

    let mut picking = SkeletonPicking2D::new();
    let snap1 = harness.session.borrow_mut().snapshot();
    picking.sync_snapshot(&mut world, &entity_to_node, &snap1);
    let g1 = {
        let ctx = make_ctx(&world, &selection, &entity_to_node, &proj);
        let _ = picking.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: screen_pt,
            },
        );
        let WorldViewPointerOutcome::Gesture(g1) = picking.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Release,
                position: screen_pt,
            },
        ) else {
            panic!("expected add-weight stroke");
        };
        g1
    };
    assert!(apply_viewport_gesture(&mut harness.session.borrow_mut(), &g1.payload).is_success());

    harness.type_text("tool-brush-strength", "1.0");
    harness.click("tool-weight-erase");
    assert_eq!(harness.binding_text("tool-brush-strength"), "-1");
    let snap2 = harness.session.borrow_mut().snapshot();
    picking.sync_snapshot(&mut world, &entity_to_node, &snap2);
    let g2 = {
        let ctx = make_ctx(&world, &selection, &entity_to_node, &proj);
        let _ = picking.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Press,
                position: screen_pt,
            },
        );
        let WorldViewPointerOutcome::Gesture(g2) = picking.pointer(
            &ctx,
            WorldViewPointer {
                phase: WorldViewPointerPhase::Release,
                position: screen_pt,
            },
        ) else {
            panic!("expected subtract-weight stroke");
        };
        g2
    };
    assert!(apply_viewport_gesture(&mut harness.session.borrow_mut(), &g2.payload).is_success());

    let sess = harness.session.borrow();
    let svc = sess.project_import_service().unwrap();
    let imported = read_imported_skin_2d(&svc, sess.editor_state(), skin_id.parse().unwrap()).unwrap();
    let entry = &acacia_animation2d::engine::skin_entries(&imported)[0];
    let ResolvedAttachment2D::Mesh {
        vertices: VertexVertices2D::Weighted { influences, .. },
        ..
    } = &entry.attachment
    else {
        panic!("expected weighted mesh");
    };
    assert!(
        !influences.vertex(0).unwrap().iter().any(|inf| inf.joint == 0),
        "negative brush strength -1.0 must remove bone 0 influence from vertex 0, got {:?}",
        influences.vertex(0)
    );
}
