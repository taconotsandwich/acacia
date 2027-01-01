//! User-action end-to-end tests driving `SkeletonAuthoringWindow2D` through
//! `LinkedEditorSession` over a real `EditorSession` (never calling
//! `SkeletonPicking2D::set_overlay_state`):
//! 1. Selecting bone, attachment, brush radius/strength, wireframe, and modes
//!    in the window publishes `SkeletonViewportOverlayState2D` on
//!    `snapshot.extensions` and drives World View strokes.
//! 2. Starting an off-thread sprite mesh bake from the window commits onto the
//!    skin and surfaces off-thread `MeshBakeError`s in the UI.
//! 3. Opening and dragging a 2D clip curve on `CurveEditor<Bezier2DCurveDomain>`
//!    commits key edits and Bezier handles, and scrubbing updates
//!    `SkeletalClipPreview2D`.

use acacia_core::{Entity, Vector2};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_animation2d::skeleton::{ResolvedAttachment2D, SkeletonPose2D, VertexVertices2D};
use acacia_animation2d::tracks::evaluate_bezier_2d;
use acacia_ecs::{Transform2D, World, WorldTransform2D};
use acacia_editor::host::EditorHost;
use acacia_editor::project::{EditorProjectError, create_unimported_project_asset, import_project_asset};
use acacia_editor::session::EditorSession;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewInfo, WorldViewPointer, WorldViewPointerOutcome,
    WorldViewPointerPhase, WorldViewProjection, WorldViewSurface,
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_editor_rs::__private::EDITOR_PACKAGE_ASSETS;
use acacia_editor_rs::native::{EditorDomOp, HostRequest, PresentationOperation, PresentationUIEvent};
use acacia_editor_rs::{CodeLoadReason, DeclaredEditorWindow, LinkedEditorSession, LinkedEditors, Value, json};
use acacia_editor_theme::viewport::ViewportPalette;
use acacia_ui_api::{
    UIActionModifiers, UIActionPayloadData, UIBindingId, UICommandError, UIDispatchPhase, UIEvent, UIEventId,
    UIEventKey, UIEventPhase, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType,
    UIPropertyId, UIValue, engine, event_codec,
};
use acacia_ui_core::UINodeDocument;
use acacia_ui_core::node_document::UINodeKind;
use glam::{Vec2, Vec3};

use crate::authoring::gestures::apply_viewport_gesture;
use crate::authoring::imported::{read_imported_clip_2d, read_imported_skeleton_2d, read_imported_skin_2d};
use crate::overlay_state::{SkeletonAuthoringTarget2D, SkeletonStrokeMode2D, SkeletonViewportOverlayState2D};
use crate::window::SkeletonAuthoringWindow2D;
use crate::world_view::SkeletonPicking2D;

const PLUGIN: &str = env!("CARGO_CRATE_NAME");
const WINDOW_ID: &str = <SkeletonAuthoringWindow2D as DeclaredEditorWindow>::ID;
const MENU_OPEN: &str = "menu:Window/2D Skeleton Authoring";

struct WindowOrtho2DProj;

impl WorldViewProjection for WindowOrtho2DProj {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        Some([-200.0, -200.0, 300.0, 300.0])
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
        Some([world.x + 200.0, 300.0 - world.y])
    }
}

#[derive(Default)]
struct DomRecording {
    elements: Vec<String>,
    bindings: BTreeMap<UIBindingId, UIValue>,
}

impl DomRecording {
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

struct AuthoringHarness {
    _temp: tempfile::TempDir,
    project_root: PathBuf,
    session: Rc<RefCell<EditorSession>>,
    linked: LinkedEditorSession,
    dom: Rc<RefCell<DomRecording>>,
    events: Rc<RefCell<Vec<PresentationUIEvent>>>,
    now_ms: Cell<f64>,
    skeleton_id: String,
    skin_id: String,
    clip_id: String,
}

fn png_bytes(width: u32, height: u32, opaque: bool) -> Vec<u8> {
    let mut img = image::RgbaImage::from_pixel(width, height, image::Rgba([0, 0, 0, 0]));
    if opaque {
        for y in 4..(height - 4) {
            for x in 4..(width - 4) {
                img.put_pixel(x, y, image::Rgba([240, 200, 120, 255]));
            }
        }
    }
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

impl AuthoringHarness {
    fn new() -> Self {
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

        let skel_toml = format!(
            "\
type = \"acacia.animation2d.skeleton2d\"
schema = \"acacia.skeleton_2d\"
version = 0
name = \"hero\"

[[bones]]
name = \"root\"
length = 10.0
[bones.setup]
position = [10.0, 20.0]
rotation = {FRAC_PI_2}
scale = [1.0, 1.0]

[[bones]]
name = \"arm\"
parent = 0
length = 12.0
[bones.setup]
position = [15.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[slots]]
name = \"root_slot\"
bone = 0

[[slots]]
name = \"arm_slot\"
bone = 1
attachment = \"blade\"
"
        );
        let skin_toml = "\
type = \"acacia.animation2d.skin2d\"
schema = \"acacia.skin_2d\"
version = 0
name = \"warrior\"
skeleton = \"project://assets/rigs/hero.acaciadata\"

[[entries]]
slot = 1
name = \"blade\"
[entries.attachment]
kind = \"mesh\"
sprite = \"project://assets/blade.png\"
uvs = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]
indices = [0, 1, 2]
hull_vertex_count = 3
[entries.attachment.vertices]
kind = \"local\"
points = [[4, 0], [12, 0], [4, 6]]
";
        let clip_toml = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"swing\"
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
values = [1.0]
";
        let opaque_png = png_bytes(24, 24, true);
        let empty_png = png_bytes(16, 16, false);
        session
            .edit_context()
            .project::<(), EditorProjectError>(|svc, state| {
                create_unimported_project_asset(svc, state, "assets/blade.png", &opaque_png)?;
                create_unimported_project_asset(svc, state, "assets/empty.png", &empty_png)?;
                create_unimported_project_asset(svc, state, "assets/rigs/hero.acaciadata", skel_toml.as_bytes())?;
                create_unimported_project_asset(svc, state, "assets/skins/warrior.acaciadata", skin_toml.as_bytes())?;
                create_unimported_project_asset(svc, state, "assets/clips/swing.acaciadata", clip_toml.as_bytes())?;
                import_project_asset(svc, state, "assets/blade.png", true)?;
                import_project_asset(svc, state, "assets/empty.png", true)?;
                import_project_asset(svc, state, "assets/rigs/hero.acaciadata", true)?;
                import_project_asset(svc, state, "assets/skins/warrior.acaciadata", true)?;
                import_project_asset(svc, state, "assets/clips/swing.acaciadata", true)?;
                Ok(())
            })
            .unwrap();

        let find_id = |s: &EditorSession, path: &str| -> String {
            s.snapshot().assets.iter().find(|a| a.path == path).unwrap().id.clone()
        };
        let skeleton_id = find_id(&session, "assets/rigs/hero.acaciadata");
        let skin_id = find_id(&session, "assets/skins/warrior.acaciadata");
        let clip_id = find_id(&session, "assets/clips/swing.acaciadata");

        let session_rc = Rc::new(RefCell::new(session));
        let dom = Rc::new(RefCell::new(DomRecording::default()));
        let events = Rc::new(RefCell::new(Vec::new()));
        let (sess_c, dom_c, ev_c) = (Rc::clone(&session_rc), Rc::clone(&dom), Rc::clone(&events));
        let tokens = Cell::new(1_u64 << 62);
        let host = Box::new(move |request| match request {
            HostRequest::Editor { api, arguments } => {
                let mut req = EditorHostRequest::new(api);
                if let Some(obj) = arguments.as_object() {
                    for (k, v) in obj {
                        req.arguments.insert(k.clone(), EditorHostValue::from_json(v.clone()));
                    }
                }
                let resp = EditorHost.dispatch(&mut sess_c.borrow_mut(), req);
                if let Some(err) = resp.error {
                    Err(err)
                } else {
                    Ok(resp
                        .value
                        .map_or_else(|| json!({ "status": "ok" }), |v| serde_json::to_value(v).unwrap()))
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
            now_ms: Cell::new(0.0),
            skeleton_id,
            skin_id,
            clip_id,
        }
    }

    fn call(&self, op: &str, args: Value) -> Value {
        self.linked
            .call(op, &args)
            .unwrap_or_else(|err| panic!("{op} failed: {err}"))
    }

    fn open_authoring_window_from_menu(&self) {
        let out = self.call("command", json!(MENU_OPEN));
        assert!(out["error"].is_null(), "menu open failed: {out}");
        self.call("windowVisibility", json!([WINDOW_ID]));
        self.call("windowPresent", json!({ WINDOW_ID: 1 }));
        self.tick_update(100.0);
    }

    fn tick_update(&self, delta_ms: f64) {
        self.now_ms.set(self.now_ms.get() + delta_ms);
        let _ = self.call("windowUpdate", json!(self.now_ms.get()));
    }

    fn push_event(&self, id: &str, key: UIEventKey, payload: &UIActionPayloadData) {
        let entity = UIEvent::new("", false, false).target();
        let mut init = engine::UIActionEventInit {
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
        let event = engine::event_from_action(init.clone()).unwrap_or_else(|| {
            init.key = UIEventId::Click.at(UIEventPhase::End);
            engine::event_from_action(init).unwrap()
        });
        self.events.borrow_mut().push(PresentationUIEvent {
            frame: 1,
            sequence: 1,
            wire: event_codec::encode_ui_event(&event).unwrap(),
        });
    }

    fn flush_events(&self, context: &str) {
        self.call("windowPresent", json!({ WINDOW_ID: 1 }));
        let snap = self.call("windowSnapshot", Value::Null);
        assert_eq!(snap["failures"], json!([]), "{context} reported window failure: {snap}");
        self.tick_update(100.0);
    }

    fn click(&self, id: &str) {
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
        self.flush_events(&format!("click on '{id}'"));
    }

    fn type_text(&self, id: &str, text: &str) {
        self.push_event(
            id,
            UIEventKey::input(UIPropertyId::TEXT),
            &UIActionPayloadData::Value(UIValue::Text(text.to_owned())),
        );
        self.flush_events(&format!("typing '{text}' into '{id}'"));
    }

    fn pointer_drag(&self, id: &str, from: [f32; 2], to: [f32; 2]) {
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
            self.flush_events(&format!("pointer gesture on '{id}'"));
        }
    }

    fn binding_text(&self, name: &str) -> String {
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

    fn binding_number(&self, name: &str) -> Option<f64> {
        self.dom
            .borrow()
            .bindings
            .get(&UIBindingId::from_name(name))
            .and_then(|v| match v {
                UIValue::Number(n) => Some(*n),
                _ => None,
            })
    }

    fn project_path(&self) -> &Path {
        &self.project_root
    }
}

#[test]
fn embedded_authoring_2d_html_compiles_and_contains_every_bound_control_id() {
    let embedded = EDITOR_PACKAGE_ASSETS
        .iter()
        .find(|asset| asset.package == "acacia-animation2d" && asset.path == "authoring-2d.html")
        .expect("package embeds authoring-2d.html");
    let (_asset, doc) = UINodeDocument::from_node_bytes(embedded.bytes).unwrap();
    let ids: Vec<&str> = doc
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            UINodeKind::Element(el) => el.dom_id.as_deref(),
            UINodeKind::Text(_) => None,
        })
        .collect();
    for expected in [
        "tool-skeleton",
        "tool-skin",
        "tool-clip",
        "tool-bone",
        "tool-slot",
        "tool-attachment",
        "tool-brush-radius",
        "tool-brush-strength",
        "tool-wireframe",
        "tool-mode-bone",
        "tool-mode-weight",
        "tool-weight-erase",
        "tool-mode-ffd",
        "tool-close",
        "bake-sprite",
        "bake-run",
        "bake-status",
        "bake-error",
        "curve-page-prev",
        "curve-page-next",
        "anim2d-curve-surface",
        "anim2d-curve-line",
        "anim2d-curve-point-0",
        "curve-apply-handles",
        "preview-time",
        "preview-scrub",
        "preview-readout",
    ] {
        assert!(
            ids.contains(&expected),
            "missing DOM id '{expected}' in authoring-2d.html"
        );
    }
}

#[test]
fn user_selects_bone_attachment_brush_and_modes_in_window_to_drive_viewport_overlay_and_strokes() {
    let harness = AuthoringHarness::new();
    harness.open_authoring_window_from_menu();

    // User configures bone 0, slot 1 ("blade"), brush radius 25, strength 1.0, wireframe, and Weight Brush mode.
    harness.type_text("tool-bone", "0");
    harness.type_text("tool-slot", "1");
    harness.type_text("tool-attachment", "blade");
    harness.type_text("tool-brush-radius", "25.0");
    harness.type_text("tool-brush-strength", "1.0");
    harness.click("tool-wireframe");
    harness.click("tool-mode-weight");

    let snap = harness.session.borrow_mut().snapshot();
    let overlay = snap
        .extensions
        .get::<SkeletonViewportOverlayState2D>()
        .expect("window UI action must publish SkeletonViewportOverlayState2D into snapshot.extensions");
    assert_eq!(overlay.selected_bone, Some(0));
    assert!(overlay.show_mesh_wireframe);
    assert!(matches!(
        &overlay.stroke_mode,
        Some(SkeletonStrokeMode2D::WeightBrush {
            slot: 1,
            attachment,
            bone_index: 0,
            radius,
            strength,
            ..
        }) if attachment == "blade" && (*radius - 25.0).abs() < 1e-4 && (*strength - 1.0).abs() < 1e-4
    ));

    // Feed the published snapshot (never calling set_overlay_state!) into SkeletonPicking2D and run a brush stroke.
    let mut world = World::new();
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let entity = world.spawn();
    let node_tf = Transform2D::identity()
        .with_local_position(Vector2::new(100.0, 50.0))
        .with_local_scale(Vector2::splat(2.0));
    world.add_component(entity, node_tf);
    world.propagate_transforms_2d();
    let mut entity_to_node = std::collections::HashMap::new();
    entity_to_node.insert(entity, "hero_node".to_owned());

    let mut picking = SkeletonPicking2D::new();
    picking.sync_snapshot(&mut world, &entity_to_node, &snap);

    // Vertex 0 of "blade" on bone 1 (setup world (10, 35) -> local (4, 0) -> skel (10, 39) -> world (120, 128)).
    let screen_pt = [120.0 + 200.0, 300.0 - 128.0];
    let proj = WindowOrtho2DProj;
    let selection = ["hero_node".to_owned()];
    let info = WorldViewInfo {
        width: 500,
        height: 500,
        scale_factor: 1.0,
        surface: WorldViewSurface::Editor,
        view_mode: ViewportViewMode::D2,
        navigation_overlay_visible: false,
        palette: ViewportPalette::from_theme(),
    };
    let ctx = WorldViewContext {
        world: &world,
        info,
        selection: &selection,
        entity_to_node: &entity_to_node,
        projection: &proj,
    };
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
        panic!("expected coalesced weight stroke gesture on pointer release");
    };
    let commit = apply_viewport_gesture(&mut harness.session.borrow_mut(), &gesture.payload);
    assert!(commit.is_success(), "weight stroke failed: {commit:?}");

    // Verify setup-pose vertex positions did not jump and bone 0 gained influence on vertex 0.
    {
        let sess = harness.session.borrow();
        let svc = sess.project_import_service().unwrap();
        let skel = read_imported_skeleton_2d(&svc, sess.editor_state(), harness.skeleton_id.parse().unwrap()).unwrap();
        let skin = read_imported_skin_2d(&svc, sess.editor_state(), harness.skin_id.parse().unwrap()).unwrap();
        let entry = acacia_animation2d::engine::skin_entries(&skin)
            .iter()
            .find(|e| e.key.slot == 1 && e.key.name == "blade")
            .unwrap();
        let ResolvedAttachment2D::Mesh { vertices, .. } = &entry.attachment else {
            panic!("expected mesh");
        };
        assert!(matches!(vertices, VertexVertices2D::Weighted { .. }));
        let mut deformed = Vec::new();
        SkeletonPose2D::new(&skel).deform_vertices(1, vertices, None, &mut deformed);
        assert!((deformed[0] - Vec2::new(10.0, 39.0)).length() < 1e-3);
    }

    // Switch through Bone Move and FFD Vertex modes via window buttons, then Close Tool.
    harness.click("tool-mode-bone");
    let bone_snap = harness.session.borrow_mut().snapshot();
    assert!(matches!(
        bone_snap
            .extensions
            .get::<SkeletonViewportOverlayState2D>()
            .and_then(|o| o.gizmo_target.as_ref()),
        Some(SkeletonAuthoringTarget2D::BoneSetup { bone_index: 0, .. })
    ));

    harness.type_text("tool-key-time", "0.5");
    harness.click("tool-mode-ffd");
    let ffd_snap = harness.session.borrow_mut().snapshot();
    assert!(matches!(
        ffd_snap
            .extensions
            .get::<SkeletonViewportOverlayState2D>()
            .and_then(|o| o.stroke_mode.as_ref()),
        Some(SkeletonStrokeMode2D::FfdDrag { key_time, .. }) if (*key_time - 0.5).abs() < 1e-4
    ));

    harness.click("tool-close");
    let closed_snap = harness.session.borrow_mut().snapshot();
    assert!(closed_snap.extensions.get::<SkeletonViewportOverlayState2D>().is_none());
    picking.sync_snapshot(&mut world, &entity_to_node, &closed_snap);
    assert_eq!(picking.overlay_state(), &SkeletonViewportOverlayState2D::default());
}

#[test]
fn user_starts_sprite_mesh_bake_from_window_commits_off_thread_and_sees_bake_errors() {
    let harness = AuthoringHarness::new();
    harness.open_authoring_window_from_menu();

    // 1. User runs a bake on an all-transparent image -> off-thread MeshBakeError surfaces in #bake-error!
    harness.type_text("tool-slot", "1");
    harness.type_text("tool-attachment", "empty_mesh");
    harness.type_text("bake-sprite", "assets/empty.png");
    harness.click("bake-run");

    let deadline = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < deadline && harness.binding_text("bake-error").is_empty() {
        harness.tick_update(100.0);
        std::thread::sleep(Duration::from_millis(15));
    }
    let err_shown = harness.binding_text("bake-error");
    assert!(
        err_shown.contains("no opaque pixels"),
        "expected empty-silhouette MeshBakeError in window UI, got '{err_shown}'"
    );

    // 2. User switches to a valid opaque PNG and clicks Bake Sprite Mesh -> off-thread bake commits onto Skin2D!
    harness.type_text("tool-attachment", "baked_blade");
    harness.type_text("bake-sprite", "assets/blade.png");
    harness.type_text("bake-spacing", "8.0");
    harness.click("bake-run");

    let deadline = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < deadline && !harness.binding_text("bake-status").starts_with("Baked ") {
        harness.tick_update(100.0);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(
        harness.binding_text("bake-status").starts_with("Baked "),
        "expected bake completion status in UI, got status='{}', error='{}'",
        harness.binding_text("bake-status"),
        harness.binding_text("bake-error")
    );
    assert!(harness.binding_text("bake-error").is_empty());

    let disk_skin = std::fs::read_to_string(harness.project_path().join("assets/skins/warrior.acaciadata")).unwrap();
    assert!(disk_skin.contains("name = \"baked_blade\""));
    assert!(disk_skin.contains("kind = \"weighted\""));

    assert!(harness.session.borrow_mut().undo().is_success());
    let undone = std::fs::read_to_string(harness.project_path().join("assets/skins/warrior.acaciadata")).unwrap();
    assert!(!undone.contains("name = \"baked_blade\""));
}

#[test]
fn user_opens_and_drags_2d_clip_curve_and_scrubs_skeletal_preview_in_window() {
    let harness = AuthoringHarness::new();
    harness.open_authoring_window_from_menu();

    // Curve point 1 is at (t=1.0, y=1.0); drag it upward by 35 px on the 360x140 surface!
    let p1_x = harness.binding_number("anim2d-curve-point-1-x").unwrap_or(355.0) as f32 + 5.0;
    let p1_y = harness.binding_number("anim2d-curve-point-1-y").unwrap_or(55.0) as f32 + 5.0;
    harness.pointer_drag("anim2d-curve-point-1", [p1_x, p1_y], [p1_x, p1_y - 35.0]);

    let dragged_val = {
        let sess = harness.session.borrow();
        let svc = sess.project_import_service().unwrap();
        let (clip, _) = read_imported_clip_2d(&svc, sess.editor_state(), harness.clip_id.parse().unwrap()).unwrap();
        // Evaluate at end of clip (t = 1.0) through SkeletalClipPreview2D!
        let skel = read_imported_skeleton_2d(&svc, sess.editor_state(), harness.skeleton_id.parse().unwrap()).unwrap();
        let mut preview =
            crate::authoring::SkeletalClipPreview2D::new(std::sync::Arc::new(skel), None, std::sync::Arc::new(clip));
        preview.scrub_to(1.0);
        preview.pose().local_poses()[1].trs.rotation
    };
    assert!(
        dragged_val > 1.2,
        "dragging curve point 1 upward in window UI must raise bone_rotate keyframe value > 1.2, got {dragged_val}"
    );

    // Select point 0 and apply cubic Bezier handles [0.2, 2.5, 0.8, 0.2] through the window UI.
    harness.pointer_drag("anim2d-curve-point-0", [5.0, 70.0], [5.0, 70.0]);
    harness.type_text("curve-cx1", "0.2");
    harness.type_text("curve-cy1", "2.5");
    harness.type_text("curve-cx2", "0.8");
    harness.type_text("curve-cy2", "0.2");
    harness.click("curve-apply-handles");

    let disk_clip = std::fs::read_to_string(harness.project_path().join("assets/clips/swing.acaciadata")).unwrap();
    assert!(
        disk_clip.contains("curve = [0.2"),
        "window Bezier handle apply must commit curve array onto clip TOML: {disk_clip}"
    );

    // Scrub SkeletalClipPreview2D to t = 0.5 through #preview-time + #preview-scrub!
    harness.type_text("preview-time", "0.5");
    harness.click("preview-scrub");
    let readout = harness.binding_text("preview-readout");
    assert!(
        readout.contains("t=0.500s"),
        "scrubbing preview in window UI must update preview-readout to t=0.500s, got '{readout}'"
    );
    let expected_mid = evaluate_bezier_2d(0.0, 0.0, [0.2, 2.5, 0.8, 0.2], 1.0, dragged_val, 0.5);
    let actual_mid = {
        let sess = harness.session.borrow();
        let (_, tool) = sess
            .preview::<crate::authoring::SkeletonAuthoringSession2D>()
            .expect("open authoring session");
        let session_rot = tool
            .clip_preview()
            .expect("active SkeletalClipPreview2D")
            .pose()
            .local_poses()[1]
            .trs
            .rotation;
        assert!((session_rot - expected_mid).abs() < 1e-3);
        let svc = sess.project_import_service().unwrap();
        let (clip, _) = read_imported_clip_2d(&svc, sess.editor_state(), harness.clip_id.parse().unwrap()).unwrap();
        let skel = read_imported_skeleton_2d(&svc, sess.editor_state(), harness.skeleton_id.parse().unwrap()).unwrap();
        let mut preview =
            crate::authoring::SkeletalClipPreview2D::new(std::sync::Arc::new(skel), None, std::sync::Arc::new(clip));
        preview.scrub_to(0.5);
        preview.pose().local_poses()[1].trs.rotation
    };
    assert!((actual_mid - expected_mid).abs() < 1e-3);
}
