//! The audio hub's real socket state and quiet-host frame/Stop latency.

#[cfg(not(test))]
#[path = "../../../acacia-editor-app/assets/scripts/rust/tests/editor/transport/backend.rs"]
mod backend;
#[cfg(test)]
use crate::transport as backend;
#[cfg(not(test))]
mod fixture;
#[cfg(test)]
use crate::audio_documents::live_fixture as fixture;

#[cfg(test)]
use crate::driver as support;
#[cfg(not(test))]
#[allow(dead_code)]
#[path = "../../../acacia-editor-app/src/tests/editor_driver.rs"]
mod support;

use std::{
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    time::{Duration, Instant},
};

use acacia_app::App;
use acacia_audio_session_editor::live::endpoint_path;
use acacia_benchmark_support::{record_measurement, set_case};
use acacia_editor_host::session_thread::SessionThread;
use acacia_ui_mount::UiDocumentStore;

const AUDIO_WINDOW: &str = "acacia-audio.window";
const LINE: &str = "audio-live-status";
const TOKEN: &str = "12345678901234567890123456789012";
const PATIENCE: Duration = Duration::from_secs(20);
const FRAMES: usize = 100;

pub fn prepare(destination: &Path) {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "the audio UI fixture must be prepared before benchmark execution"
    );
    let project = destination.join("project");
    std::fs::create_dir_all(&project).expect("create the audio UI fixture project");
    support::prepare_document(destination).expect("compile the audio UI fixture document");
    std::fs::write(
        project.join("acacia.toml"),
        r#"[project]
name = "audio-live-benchmark"
version = "0.1.0"
[engine]
version = "0.1.0"
[engine.packages]
enabled = ["acacia-ui", "acacia-audio"]
"#,
    )
    .expect("write the audio UI fixture manifest");
    let worker = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("the benchmark build stages the import fixture worker"),
    );
    assert!(
        worker.is_file(),
        "the import fixture worker is not prepared"
    );
    let imports = acacia_import::ProjectImportService::open_with_worker(
        &project,
        acacia_import::HostPluginRole::Client,
        &acacia_asset::ImportTarget::editor(),
        &worker,
    )
    .unwrap();
    imports.import_all().unwrap();
    imports.shutdown().unwrap();
}

struct Editor {
    app: App,
    thread: Option<SessionThread>,
}

impl Editor {
    fn open(project: &Path) -> Self {
        assert!(
            project.join("acacia.toml").is_file(),
            "audio UI fixture is not prepared"
        );
        let (_, mut session) = acacia_editor_host::project_init::open_project(project).unwrap();
        assert!(session.new_world(None).is_success());
        let (mut app, thread, _) = support::fixture_from(fixture::linked_thread(session));
        thread
            .handle()
            .with_services(|services| {
                services
                    .reload_extensions(None)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            })
            .unwrap()
            .unwrap();
        thread
            .handle()
            .with_session(|session| {
                session
                    .install_play_backend(backend::Backend::default())
                    .unwrap();
            })
            .unwrap();
        support::run_until_idle(&mut app);
        fixture::show_window_over(&mut app, &thread, "viewport", AUDIO_WINDOW);
        app.world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .ingest(&acacia_window::WindowEvent {
                id: acacia_window::PRIMARY_WINDOW_ID,
                kind: acacia_window::WindowEventKind::Focused(true),
            });
        support::run_until_idle(&mut app);
        thread
            .handle()
            .run_frames(Duration::from_millis(2), std::task::Waker::noop().clone());
        Self {
            app,
            thread: Some(thread),
        }
    }

    fn thread(&self) -> &SessionThread {
        self.thread.as_ref().unwrap()
    }

    fn shown(&self) -> String {
        let store = self.app.world.resource::<UiDocumentStore>();
        store
            .iter()
            .find_map(|(_, document)| {
                let element = document.element_handle(LINE)?;
                acacia_ui_mount::presentation_text(document, element).ok()
            })
            .unwrap_or_default()
    }

    fn frame(&mut self) {
        self.thread().handle().with_services(|_| ()).unwrap();
        fixture::carry_declarations(&mut self.app, self.thread.as_ref().unwrap());
        support::run_until_idle(&mut self.app);
    }

    fn settle(&mut self, part: &str, mut peer: impl FnMut()) {
        let deadline = Instant::now() + PATIENCE;
        while !self.shown().contains(part) {
            peer();
            assert!(
                Instant::now() < deadline,
                "audio line never said {part}: {}; console {:?}",
                self.shown(),
                self.thread().handle().read().snapshot.console_entries
            );
            std::thread::sleep(Duration::from_millis(10));
            self.frame();
        }
    }

    fn enter_play(&mut self) {
        self.thread()
            .handle()
            .with_session(|session| {
                assert!(session.enter_play_mode().unwrap().is_success());
            })
            .unwrap();
        support::run_until_idle(&mut self.app);
    }

    fn exit_play(&mut self) {
        self.thread()
            .handle()
            .with_session(|session| {
                assert!(session.exit_play_mode().unwrap().is_success());
            })
            .unwrap();
        support::run_until_idle(&mut self.app);
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.app.shutdown();
        if let Some(thread) = self.thread.take() {
            let _ = thread.stop();
        }
    }
}

fn publish(project: &Path, address: SocketAddr) {
    let path = endpoint_path(project);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        path,
        format!(r#"{{"address":"{address}","token":"{TOKEN}"}}"#),
    )
    .unwrap();
}

struct HangWatchdog(std::sync::mpsc::Sender<()>);

impl HangWatchdog {
    fn start() -> Self {
        let (completed, completion) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if matches!(
                completion.recv_timeout(Duration::from_secs(60)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) {
                eprintln!("editor audio-live workload hang watchdog expired");
                std::process::abort();
            }
        });
        Self(completed)
    }
}

impl Drop for HangWatchdog {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

fn run(destination: &Path, timed: bool) -> (Duration, Duration) {
    initialize_editor_registry();
    let _watchdog = HangWatchdog::start();
    let project = destination.join("project");
    let mut editor = Editor::open(&project);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    publish(&project, listener.local_addr().unwrap());
    editor.enter_play();
    let mut accepted = Vec::<TcpStream>::new();
    let mut accept = || {
        if let Ok((stream, _)) = listener.accept() {
            accepted.push(stream);
        }
    };
    editor.settle("not answering", &mut accept);
    let mut slowest = Duration::ZERO;
    for _ in 0..FRAMES {
        accept();
        let frame = Instant::now();
        editor.frame();
        let elapsed = frame.elapsed();
        if timed {
            slowest = slowest.max(elapsed);
        } else {
            assert!(
                elapsed < Duration::from_secs(5),
                "a frame must not wait for the live client's 10 s give-up timeout"
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(accepted.len(), 1);
    let stop = Instant::now();
    editor.exit_play();
    editor.settle("Not playing", || {});
    let stop_time = if timed {
        stop.elapsed()
    } else {
        Duration::ZERO
    };
    drop(editor);
    if !timed {
        assert!(
            stop.elapsed() < Duration::from_secs(5),
            "Stop and cleanup must not wait for the live client's 10 s give-up timeout"
        );
    }
    (slowest, stop_time)
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn check() {
    let fixture = tempfile::tempdir().unwrap();
    prepare(fixture.path());
    run(fixture.path(), false);
}

#[allow(dead_code)]
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [action, _, destination] if action == "prepare" => prepare(Path::new(destination)),
        [action, destination] if action == "run" => {
            let (frame, stop) = run(Path::new(destination), true);
            set_case("editor.audio-live.frame");
            record_measurement("nanoseconds", frame.as_nanos() as f64);
            set_case("editor.audio-live.stop");
            record_measurement("nanoseconds", stop.as_nanos() as f64);
        }
        _ => panic!("expected prepare ROOT DEST or run DEST"),
    }
}

#[cfg(test)]
fn initialize_editor_registry() {
    crate::initialize_editor_registry();
}

#[cfg(not(test))]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_editor_app::register(&mut registry);
        acacia_editor_ui::register(&mut registry);
        acacia_audio_workspace_editor::register(&mut registry);
        acacia_audio_authoring_editor::register(&mut registry);
        acacia_audio_media_editor::register(&mut registry);
        acacia_audio_mixer_editor::register(&mut registry);
        acacia_audio_monitor_editor::register(&mut registry);
        acacia_audio_session_editor::register(&mut registry);
        acacia_audio_spatial_editor::register(&mut registry);
        #[cfg(feature = "graph")]
        acacia_graph_editor::register(&mut registry);
        #[cfg(feature = "timeline")]
        acacia_timeline_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
