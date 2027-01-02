//! Editor code on the session thread presents into the shell's UI world: what
//! it writes reaches that world with the next frame, and what the world's
//! canvases raise reaches it in the frame they raised it.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_editor_host::presentation::{
    self, EditorDomForwarder, EditorDomOp, PresentationEndpoint, apply_editor_dom_ops,
};
use acacia_events::{EngineEventQueue, entity_to_u64};
use acacia_scripting_core::StatusCode;
use acacia_ui_api::{UIBindingId, UIEventId, UIEventPhase, UIValue};
use acacia_ui_ffi::UIDomFallback;
use acacia_ui_mount::{UIActionQueueExt, UIDocumentStore};

use crate::presentation::{
    EditorPresentation, MountedCanvases, ProxyFallback, forward_placements, forward_presentation,
};
use acacia_editor_host::session_thread::{
    EditorOverlayCanvases, EditorSettingsPageCanvas, EditorWindowCanvases, SessionHandle, SessionThread,
};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(2);
const QUIET: Duration = Duration::from_millis(200);
const HANDOFF_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
impl Wakes {
    fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}
fn watched(handle: &SessionHandle) -> Arc<Wakes> {
    let wakes = Arc::new(Wakes::default());
    handle.run_frames(TICK, Waker::from(wakes.clone()));
    handle.with_session(|_| ());
    wakes
}
pub(crate) fn live_session() -> (SessionThread, acacia_console::LogCollectorSender) {
    crate::initialize_editor_registry();
    let (logs, receiver) = acacia_console::LogCollector::channel();
    let thread = SessionThread::spawn_services(move || {
        use acacia_editor_host::{
            editor_services::{EditorServiceInputs, EditorServices},
            world_view::WorldViews,
        };
        use acacia_rendering_editor::viewport::ViewportRenderer;
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(acacia_editor::session::EditorSession::default())),
            managed_editor: std::rc::Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(WorldViews {
                viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
                thumbnails: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            }),
            logs: receiver,
        })
        .map_err(Into::into)
    })
    .expect("spawn the live session thread");
    (thread, logs)
}
fn settles(handle: &SessionHandle) -> bool {
    let started = Instant::now();
    let mut revision = handle.revision();
    let mut since = Instant::now();
    while started.elapsed() < HANDOFF_TIMEOUT {
        std::thread::sleep(TICK);
        let now = handle.revision();
        if now != revision {
            revision = now;
            since = Instant::now();
        } else if since.elapsed() >= QUIET {
            return true;
        }
    }
    false
}

/// An editor window's document: one writable text run and one button.
const PANEL: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<label id="note">authored</label>"#,
    r#"<button id="go">Go</button>"#,
    r#"</body></html>"#,
);

/// A UI world with one canvas mounting [`PANEL`], and the forwarder that
/// presents it.
fn panel_world() -> (World, Entity, EditorDomForwarder) {
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(EngineEventQueue::new());
    let canvas = world.spawn();
    let instance = acacia_ui_mount::MountedUIInstance::mount(
        &mut world,
        canvas,
        Arc::new(acacia_editor_test_support::ui_documents::document(PANEL)),
        None,
    );
    world.resource_mut::<UIDocumentStore>().insert(canvas, instance);
    let mut forwarder = EditorDomForwarder::default();
    forwarder.present(canvas);
    (world, canvas, forwarder)
}

/// The shell's UI world: [`panel_world`], presenting to the session `handle`
/// reaches.
fn shell(handle: &SessionHandle) -> (World, Entity) {
    let (mut world, canvas, forwarder) = panel_world();
    world.insert_resource(forwarder);
    world.insert_resource(handle.clone());
    (world, canvas)
}

fn element(world: &World, canvas: Entity, authored_id: &str) -> Entity {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .and_then(|mounted| mounted.element_handle(world, authored_id))
        .expect("the panel authors the id")
}

fn text(world: &World, canvas: Entity, element: Entity) -> String {
    let store = world.resource::<UIDocumentStore>();
    acacia_ui_mount::presentation_text(world, store.get(canvas).expect("the canvas mounts"), element)
        .expect("the element has a text run")
}

#[test]
fn editor_code_is_handed_a_canvas_once_its_document_is_mounted() {
    let (mut world, mounted, _) = panel_world();
    let empty = world.spawn();
    let surfaces = |world: &World| {
        let presented = MountedCanvases::of(world);
        (presented.windows, presented.overlays, presented.settings_page)
    };
    let present = |world: &mut World, canvas: Entity| {
        world.insert_resource(EditorWindowCanvases([("window".into(), canvas)].into()));
        world.insert_resource(EditorOverlayCanvases(
            [
                ("ready".into(), [("overlay".into(), mounted)].into()),
                ("viewport".into(), [("overlay".into(), canvas)].into()),
            ]
            .into(),
        ));
        world.insert_resource(EditorSettingsPageCanvas(Some((3, canvas))));
    };

    present(&mut world, empty);
    assert_eq!(
        surfaces(&world),
        (
            BTreeMap::new(),
            [("ready".into(), [("overlay".into(), mounted)].into())].into(),
            None
        ),
        "a canvas whose document is not mounted yet waits"
    );

    present(&mut world, mounted);
    assert_eq!(
        surfaces(&world),
        (
            [("window".into(), mounted)].into(),
            [
                ("ready".into(), [("overlay".into(), mounted)].into()),
                ("viewport".into(), [("overlay".into(), mounted)].into()),
            ]
            .into(),
            Some((3, mounted))
        )
    );
}

/// Have editor code on the session thread write `text` to `element`.
fn write(handle: &SessionHandle, canvas: Entity, element: Entity, text: &'static str) {
    let written = handle.with_services(move |_| {
        presentation::bound().map(|proxy| {
            proxy.record_op(EditorDomOp::SetTextContent {
                canvas: entity_to_u64(canvas),
                element: entity_to_u64(element),
                text: text.to_owned(),
            })
        })
    });
    assert_eq!(written, Some(Some(Ok(()))), "the session records the write");
}

/// Report a click on `element`, as the shell's input does.
fn click(world: &mut World, canvas: Entity, element: Entity) {
    let pointer =
        acacia_ui_api::UIPointerFacts::new(acacia_ui_api::UIPointerId::new(1), acacia_ui_api::UIPointerType::Mouse)
            .with_button(acacia_ui_api::UIPointerButton::Primary)
            .with_buttons(acacia_ui_api::UIPointerButtons::NONE)
            .with_window_x(1.0)
            .with_window_y(2.0)
            .with_delta_x(0.0)
            .with_delta_y(0.0)
            .with_pressure(0.0)
            .with_click_count(1);
    assert!(world.resource_mut::<EngineEventQueue>().push_ui_action(
        canvas,
        acacia_ui_mount::UIActionSource {
            node: element,
            ..Default::default()
        },
        acacia_core::engine::window_id_from_raw(1),
        UIEventId::Click.at(UIEventPhase::End),
        acacia_ui_api::UIActionModifiers::NONE,
        acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Pointer(pointer)),
    ));
}

/// The DOM ops of the first frame the session hands over that carries any.
fn next_presentation(handle: &SessionHandle) -> Option<Vec<EditorDomOp>> {
    let started = Instant::now();
    while started.elapsed() < HANDOFF_TIMEOUT {
        match handle.take_frame() {
            Some(frame) if !frame.presentation.is_empty() => return Some(frame.presentation),
            _ => std::thread::sleep(TICK),
        }
    }
    None
}

#[test]
fn what_editor_code_writes_on_the_session_thread_reaches_the_shell_world_with_the_next_frame() {
    let (thread, _logs) = live_session();
    let handle = thread.handle();
    let (mut shell, canvas) = shell(&handle);
    forward_presentation(&mut shell);
    let note = element(&shell, canvas, "note");
    let wakes = watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    handle.take_frame();
    let woken = wakes.count();

    let written = handle.with_services(move |_| {
        let proxy = presentation::bound()?;
        let recorded = proxy.record_op(EditorDomOp::SetTextContent {
            canvas: entity_to_u64(canvas),
            element: entity_to_u64(note),
            text: "written by the session".into(),
        });
        Some((proxy.presents(canvas), recorded))
    });
    assert_eq!(
        written,
        Some(Some((true, Ok(())))),
        "editor code on the session thread presents into the canvas the shell presents to it"
    );
    assert_eq!(
        text(&shell, canvas, note),
        "authored",
        "a write waits for the frame that carries it"
    );

    let ops = next_presentation(&handle).expect("the next frame carries the write");
    assert!(wakes.count() > woken, "a write wakes an idle frontend");
    assert_eq!(ops.len(), 1);
    apply_editor_dom_ops(&mut shell, &ops);
    assert_eq!(text(&shell, canvas, note), "written by the session");
    thread.stop().unwrap();
}

#[test]
fn a_write_still_waiting_for_its_frame_cannot_take_back_a_later_one() {
    let (thread, _logs) = live_session();
    let handle = thread.handle();
    let (mut shell, canvas) = shell(&handle);
    forward_presentation(&mut shell);
    let note = element(&shell, canvas, "note");
    let go = element(&shell, canvas, "go");
    let wakes = watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    handle.take_frame();
    let woken = wakes.count();

    // A tick parks this write for the next frame, after the shell took this
    // frame's and before it forwards this frame's input.
    write(&handle, canvas, note, "older");
    let started = Instant::now();
    while wakes.count() == woken {
        assert!(started.elapsed() < HANDOFF_TIMEOUT, "no tick parked the write");
        std::thread::sleep(TICK);
    }

    // What a handler writes when it reads the click comes after it.
    write(&handle, canvas, note, "newer");
    click(&mut shell, canvas, go);
    forward_presentation(&mut shell);
    assert_eq!(
        text(&shell, canvas, note),
        "newer",
        "the shell's forward brings both writes, oldest first"
    );

    let parked = handle.take_frame().map_or_else(Vec::new, |frame| frame.presentation);
    apply_editor_dom_ops(&mut shell, &parked);
    assert_eq!(
        text(&shell, canvas, note),
        "newer",
        "the next frame does not bring the older write back"
    );
    thread.stop().unwrap();
}

#[test]
fn an_action_raised_on_a_presented_canvas_reads_on_the_session_thread_in_the_same_frame() {
    let (thread, _logs) = live_session();
    let handle = thread.handle();
    let (mut shell, canvas) = shell(&handle);
    let go = element(&shell, canvas, "go");

    // One shell frame, with no session tick in it: input reports the click,
    // then `Update` forwards it before editor code reads.
    click(&mut shell, canvas, go);
    forward_presentation(&mut shell);
    let read: Vec<_> = handle
        .with_services(move |_| {
            let events = presentation::bound()?.take_events(canvas);
            Some(
                events
                    .into_iter()
                    .map(|event| {
                        acacia_ui_api::event_codec::decode_ui_event(
                            &event.wire,
                            Some(canvas),
                            Some(event.frame),
                            Some(event.sequence),
                        )
                        .unwrap()
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .flatten()
        .expect("the session thread reads the canvas's events");

    let (_, owner) = shell.resource::<EngineEventQueue>().ui_events_since(0, Some(canvas));
    assert_eq!(read, owner, "it reads what the shell's world answers");
    let clicks = read
        .iter()
        .filter(|event| event.event_type() == "click" && event.target() == go)
        .count();
    assert_eq!(clicks, 1);
    thread.stop().unwrap();
}

#[test]
fn input_no_handler_reads_reaches_a_busy_session_without_holding_up_the_frame() {
    use std::sync::atomic::AtomicBool;

    let (thread, _logs) = live_session();
    let handle = thread.handle();
    let (mut shell, canvas) = shell(&handle);
    forward_presentation(&mut shell);
    let go = element(&shell, canvas, "go");
    shell.resource_mut::<EditorDomForwarder>().withdraw(canvas);

    // A long submitted command, such as an import, holds the session thread.
    let (release, held) = std::sync::mpsc::channel::<()>();
    let (entered, busy) = std::sync::mpsc::channel();
    handle.submit(move |_| {
        entered.send(()).unwrap();
        let _ = held.recv();
        acacia_editor::session::EditorCommandResult::no_op("Held.", "editor", Vec::new())
    });
    busy.recv_timeout(HANDOFF_TIMEOUT).unwrap();
    // A forward that waited for the session would wait for this release.
    let released = Arc::new(AtomicBool::new(false));
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let watchdog = {
        let released = released.clone();
        std::thread::spawn(move || {
            if stopped.recv_timeout(HANDOFF_TIMEOUT).is_err() {
                released.store(true, Ordering::SeqCst);
            }
            let _ = release.send(());
        })
    };
    click(&mut shell, canvas, go);
    forward_presentation(&mut shell);
    let waited = released.load(Ordering::SeqCst);
    let _ = stop.send(());
    watchdog.join().unwrap();
    assert!(!waited, "the frame waited for the busy session");

    let presents = handle.with_services(move |_| presentation::bound().map(|proxy| proxy.presents(canvas)));
    assert_eq!(
        presents,
        Some(Some(false)),
        "once free, the session takes in the delivery the frame did not wait for"
    );
    thread.stop().unwrap();
}

/// A panel that scrolls, with a row in it.
const SCROLLED: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#panel { width: 200px; height: 100px; overflow: auto; } #row { width: 40px; height: 400px; }"#,
    r#"</style></head><body><div id="panel"><div id="row"></div></div></body></html>"#,
);

/// What editor code on the session thread reads through the C exports for the
/// box of `row` and the scroll of `panel`.
fn read_positions(handle: &SessionHandle, canvas: Entity, panel: Entity, row: Entity) -> ([f32; 4], [f32; 2]) {
    use acacia_scripting_core::StatusCode;

    handle
        .with_services(move |_| {
            let mut rect = acacia_ui_ffi::FfiDomRect::default();
            let mut offset = acacia_scripting_core::FfiVec2 { x: 0.0, y: 0.0 };
            assert_eq!(
                acacia_ui_ffi::acacia_ui_element_get_bounding_client_rect(
                    canvas.into(),
                    row.into(),
                    (&mut rect).into()
                ),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_ui_ffi::acacia_ui_element_get_scroll_offset(canvas.into(), panel.into(), (&mut offset).into()),
                StatusCode::Ok
            );
            ([rect.x, rect.y, rect.width, rect.height], [offset.x, offset.y])
        })
        .expect("the session thread answers")
}

#[test]
fn editor_code_reads_where_an_element_is_on_the_frame_after_it_moved() {
    use acacia_ui_mount::test_support::systems::{input_canvas, node_index, settle_documents, with_canvas_mut};

    let (thread, _logs) = live_session();
    let handle = thread.handle();
    let (mut shell, canvas) = input_canvas(SCROLLED, 400, 300);
    let mut forwarder = EditorDomForwarder::default();
    forwarder.present(canvas);
    shell.insert_resource(forwarder);
    shell.insert_resource(handle.clone());
    let panel = node_index(&shell, canvas, "#panel");
    let row = node_index(&shell, canvas, "#row");
    forward_presentation(&mut shell);
    assert_eq!(
        read_positions(&handle, canvas, panel, row),
        ([0.0, 0.0, 40.0, 400.0], [0.0, 0.0])
    );

    with_canvas_mut(&mut shell, canvas, |world, state| {
        acacia_ui_mount::presentation::try_presentation_set_scroll_offset(
            world,
            state,
            None,
            canvas,
            panel,
            [0.0, 30.0],
        )
        .expect("the panel scrolls");
    });
    settle_documents(&mut shell);
    acacia_ui_mount::systems::ui_semantics_system(&mut shell);
    forward_placements(&mut shell);
    assert_eq!(
        read_positions(&handle, canvas, panel, row),
        ([0.0, -30.0, 40.0, 400.0], [0.0, 30.0])
    );
    thread.stop().unwrap();
}

#[test]
fn a_write_from_editor_code_answers_why_the_window_cannot_take_it() {
    let (world, canvas, mut forwarder) = panel_world();
    let presentation = EditorPresentation::default();
    presentation
        .0
        .receive(forwarder.forward(&world).expect("the canvas is sent"));
    let fallback = ProxyFallback(presentation.0.clone());
    let note = element(&world, canvas, "note");

    assert_eq!(
        fallback.set_binding(canvas, UIBindingId::from_name("missing"), UIValue::Boolean(true)),
        Err(StatusCode::InvalidArgument)
    );
    assert_eq!(
        fallback.set_hidden(canvas, Entity::new(999, 99), true),
        Err(StatusCode::EntityDead)
    );
    assert_eq!(fallback.set_hidden(canvas, note, true), Ok(true));
    assert_eq!(presentation.take().len(), 1, "a refused write is not replayed");
}

#[test]
fn an_image_editor_code_sets_reaches_the_element_in_the_shell_world() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_ui_mount::{UIImage, UIImageParts, element_image, ui_image_from_parts};

    let (mut world, canvas, mut forwarder) = panel_world();
    let presentation = EditorPresentation::default();
    presentation
        .0
        .receive(forwarder.forward(&world).expect("the canvas is sent"));
    let fallback = ProxyFallback(presentation.0.clone());
    let go = element(&world, canvas, "go");
    let id = acacia_core::AssetId::new();
    let textures = [
        TextureRefParts::Texture(id),
        TextureRefParts::RenderTexture(id),
        TextureRefParts::RuntimeTexture(7),
        TextureRefParts::RuntimeRenderTexture(8),
        TextureRefParts::Nil,
    ];
    let images = textures
        .map(|parts| UIImage::from(texture_ref_from_parts(parts)))
        .into_iter()
        .chain(ui_image_from_parts(UIImageParts::Sprite(id)));
    for image in images {
        assert_eq!(fallback.set_image(canvas, go, image), Ok(()));
        apply_editor_dom_ops(&mut world, &presentation.take());
        assert_eq!(element_image(&world, canvas, go), image);
    }
}
