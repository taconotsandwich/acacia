//! Editor code on the session thread presents into the shell's UI world: what
//! it writes reaches that world with the next frame, and what the world's
//! canvases raise reaches it in the frame they raised it.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui::script::{UiPresentationProxy, apply_presentation_messages};
use acacia_ui::{UiActionStream, UiDocumentStore, UiElementId, UiEventId, UiEventPhase};
use acacia_ui_api as api;

use crate::presentation::forward_presentation;
use acacia_editor_host::session_thread::{SessionHandle, SessionThread};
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
fn live_session(temp: &tempfile::TempDir) -> (SessionThread, acacia_console::LogCollectorSender) {
    let recents = temp.path().join("recent-projects.toml");
    let (logs, receiver) = acacia_console::LogCollector::channel();
    let thread = SessionThread::spawn_services(move || {
        use acacia_editor_host::{
            editor_services::{EditorServiceInputs, EditorServices},
            viewport_contract::ViewportRenderer,
            world_view::WorldViews,
        };
        let session = acacia_editor::session::EditorSession::default().with_launcher(
            acacia_editor::recent::LauncherService::with_recents_path(recents),
        );
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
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
    r#"<html><body>"#,
    r#"<label id="note">authored</label>"#,
    r#"<button id="go">Go</button>"#,
    r#"</body></html>"#,
);

/// The shell's UI world, with one canvas mounting [`PANEL`] that it presents
/// to the session `handle` reaches.
fn shell(handle: &SessionHandle) -> (World, Entity) {
    let mut world = World::new();
    world.insert_resource(UiDocumentStore::new());
    world.insert_resource(UiActionStream::new());
    let canvas = world.spawn();
    world.resource_mut::<UiDocumentStore>().insert(
        canvas,
        acacia_ui::MountedUiInstance::new(Arc::new(document(PANEL)), None),
    );
    let mut forwarder = acacia_ui::script::UiPresentationForwarder::default();
    forwarder.present(canvas);
    world.insert_resource(forwarder);
    world.insert_resource(handle.clone());
    (world, canvas)
}

fn document(markup: &str) -> acacia_ui::CompiledUiDocument {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("tests/document.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
}

fn element(world: &World, canvas: Entity, authored_id: &str) -> UiElementId {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .and_then(|mounted| mounted.element_handle(authored_id))
        .expect("the panel authors the id")
}

fn text(world: &World, canvas: Entity, element: UiElementId) -> String {
    let store = world.resource::<UiDocumentStore>();
    acacia_ui::presentation_text(store.get(canvas).expect("the canvas mounts"), element)
        .expect("the element has a text run")
}

/// One command batch setting `element`'s text, as managed code writes one.
fn set_text(element: UiElementId, text: &str) -> Vec<u8> {
    let mut writer = api::UiMessageWriter::new(api::UiMessageRootKind::PresentationCommands);
    let text = writer.push_str(text).unwrap();
    let command = api::UiPresentationCommand::new(api::UiPresentationCommandData::TrySet(
        api::UiCommandTargetValue {
            command: api::UiCommandId::new(1),
            element,
            property: api::UiPropertyId::TEXT,
            value: api::UiPropertyValue::new(api::UiPropertyValueData::String(text)),
        },
    ));
    let commands = writer.push_list(&[command]).unwrap();
    writer
        .finish(&api::UiPresentationCommands {
            producing_frame: 0,
            commands,
        })
        .unwrap()
}

/// Have editor code on the session thread write `text` to `element`.
fn write(handle: &SessionHandle, element: UiElementId, text: &'static str) {
    let written = handle.with_services(move |_| {
        UiPresentationProxy::bound().map(|proxy| proxy.execute(&set_text(element, text)).is_ok())
    });
    assert_eq!(written, Some(Some(true)), "the session records the write");
}

/// Report a click on `element`, as the shell's input does.
fn click(world: &mut World, canvas: Entity, element: UiElementId) {
    let pointer = acacia_ui::UiPointerFacts {
        pointer: acacia_ui::UiPointerId::new(1),
        pointer_type: acacia_ui::UiPointerType::Mouse,
        button: acacia_ui::UiPointerButton::Primary,
        buttons: acacia_ui::UiPointerButtons::EMPTY,
        window_x: 1.0,
        window_y: 2.0,
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: acacia_ui::UiUnitScalar::ZERO,
        click_count: 1,
    };
    assert!(world.resource_mut::<UiActionStream>().push(
        canvas,
        acacia_ui::UiActionSource {
            node: 0,
            element,
            ..Default::default()
        },
        1,
        UiEventId::Click.at(UiEventPhase::End),
        acacia_ui::UiActionModifiers::EMPTY,
        acacia_ui::UiActionPayload::new(acacia_ui::UiActionPayloadData::Pointer(pointer)),
    ));
}

/// The presentation batches of the frames the session hands over, from the
/// first frame that carries any.
fn next_presentation(handle: &SessionHandle) -> Option<Vec<Vec<u8>>> {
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
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();
    let (mut shell, canvas) = shell(&handle);
    forward_presentation(&mut shell);
    let note = element(&shell, canvas, "note");
    let wakes = watched(&handle);
    assert!(settles(&handle), "an idle session keeps finding news");
    handle.take_frame();
    let woken = wakes.count();

    let written = handle.with_services(move |_| {
        let proxy = UiPresentationProxy::bound()?;
        let written = proxy.execute(&set_text(note, "written by the session"));
        Some((proxy.presents(canvas), written.is_ok()))
    });
    assert_eq!(
        written,
        Some(Some((true, true))),
        "editor code on the session thread presents into the canvas the shell presents to it"
    );
    assert_eq!(
        text(&shell, canvas, note),
        "authored",
        "a write waits for the frame that carries it"
    );

    let batches = next_presentation(&handle).expect("the next frame carries the write");
    assert!(wakes.count() > woken, "a write wakes an idle frontend");
    assert_eq!(batches.len(), 1);
    apply_presentation_messages(&shell, &batches);
    assert_eq!(text(&shell, canvas, note), "written by the session");
    thread.stop().unwrap();
}

#[test]
fn a_write_still_waiting_for_its_frame_cannot_take_back_a_later_one() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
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
    write(&handle, note, "older");
    let started = Instant::now();
    while wakes.count() == woken {
        assert!(
            started.elapsed() < HANDOFF_TIMEOUT,
            "no tick parked the write"
        );
        std::thread::sleep(TICK);
    }

    // What a handler writes when it reads the click comes after it.
    write(&handle, note, "newer");
    click(&mut shell, canvas, go);
    forward_presentation(&mut shell);
    assert_eq!(
        text(&shell, canvas, note),
        "newer",
        "the shell's forward brings both writes, oldest first"
    );

    let parked = handle
        .take_frame()
        .map_or_else(Vec::new, |frame| frame.presentation);
    apply_presentation_messages(&shell, &parked);
    assert_eq!(
        text(&shell, canvas, note),
        "newer",
        "the next frame does not bring the older write back"
    );
    thread.stop().unwrap();
}

#[test]
fn an_action_raised_on_a_presented_canvas_reads_on_the_session_thread_in_the_same_frame() {
    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();
    let (mut shell, canvas) = shell(&handle);
    let go = element(&shell, canvas, "go");

    // One shell frame, with no session tick in it: input reports the click,
    // then `Update` forwards it before editor code reads.
    click(&mut shell, canvas, go);
    forward_presentation(&mut shell);
    let start = acacia_ui::UiActionCursor::new(0);
    let read = handle
        .with_services(move |_| {
            UiPresentationProxy::bound()?
                .read_actions(start, Some(canvas))
                .ok()
        })
        .flatten()
        .expect("the session thread reads the canvas's actions");

    let owner = shell
        .resource::<UiActionStream>()
        .read(start, Some(canvas))
        .unwrap();
    assert_eq!(read, owner, "it reads what the shell's world answers");
    let message = acacia_ui::UiMessage::parse(&read).unwrap();
    let batch = message.root::<acacia_ui::UiActionBatch>().unwrap();
    let clicks = message
        .list(batch.events)
        .unwrap()
        .into_iter()
        .filter(|event| event.what() == (UiEventId::Click, UiEventPhase::End) && event.source == go)
        .count();
    assert_eq!(clicks, 1);
    thread.stop().unwrap();
}

#[test]
fn input_no_handler_reads_reaches_a_busy_session_without_holding_up_the_frame() {
    use std::sync::atomic::AtomicBool;

    let temp = tempfile::tempdir().unwrap();
    let (thread, _logs) = live_session(&temp);
    let handle = thread.handle();
    let (mut shell, canvas) = shell(&handle);
    forward_presentation(&mut shell);
    let go = element(&shell, canvas, "go");
    shell
        .resource_mut::<acacia_ui::script::UiPresentationForwarder>()
        .withdraw(canvas);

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

    let presents = handle
        .with_services(move |_| UiPresentationProxy::bound().map(|proxy| proxy.presents(canvas)));
    assert_eq!(
        presents,
        Some(Some(false)),
        "once free, the session takes in the delivery the frame did not wait for"
    );
    thread.stop().unwrap();
}
