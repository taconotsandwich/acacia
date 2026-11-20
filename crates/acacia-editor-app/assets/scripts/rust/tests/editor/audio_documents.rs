//! Audio documents authored end to end through the host routes: created,
//! edited, saved, reopened, undone and redone, with invalid references and
//! edits from outside the editor refused. The paired flow holds the package's
//! Rust window and a CoreClr window to the same behavior; what only the
//! package's window has (its panels, the mixer, the graph hub) runs on its own.

use super::window_fixture::Backend;
use super::*;
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    managed_editor::{
        fixture::{build_fixture_assembly, managed_editor_dir},
        presentation::EditorDeclarationSnapshot,
    },
    render_coordinator::VisibleRenderers,
    viewport_contract::ViewportRenderer,
};
use acacia_editor_ui::{authoring::EditorAuthoring, dock::EditorDock};

#[path = "audio_documents/graph.rs"]
mod graph;
#[path = "audio_documents/hub.rs"]
mod hub;
#[path = "audio_documents/mixer.rs"]
mod mixer;
#[path = "audio_documents/paired.rs"]
mod paired;
#[path = "audio_documents/panels.rs"]
mod panels;
#[path = "audio_documents/picker.rs"]
mod picker;
#[path = "audio_documents/workflow.rs"]
mod workflow;

const MANAGED_WINDOW: &str = "fixture.audio-documents";
const MANAGED_SOURCE: &str = include_str!("audio_documents/documents_window.cs");
const MANAGED_DOCUMENT: &str = include_str!("audio_documents/AudioDocuments.html");
pub(super) const AUDIO_WINDOW: &str = "acacia-audio.window";
const MIXER_WINDOW: &str = "acacia-audio.mixer";

const SOURCE: &str = "audio-source-text";
const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const SAVE: &str = "audio-doc-save";
const RELOAD: &str = "audio-doc-reload";
const UNDO: &str = "audio-doc-undo";
const REDO: &str = "audio-doc-redo";
const DOCUMENT_TITLE: &str = "audio-doc-title";
const PANEL_PICKER: &str = "audio-doc-panels";
const PANEL_OPTION: &str = "audio-doc-panel";
const CLOSE: &str = "audio-doc-close";

const MIXER_PATH: &str = "settings/project/audio_mixer.acaciadata";
const MIXER: &str = "type = \"AudioMixerSettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses]]\nname = \"Stems\"\nid = 2\nparent = \"Music\"\n";

pub(super) const EVENT_PATH: &str = "assets/audio/footstep.acaciadata";
const EVENT: &str = "# Footsteps on every surface.\ntype = \"acacia.audio.audioevent\"\nname = \"footstep\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";
const SNAPSHOT_PATH: &str = "assets/audio/underwater.acaciadata";
const SNAPSHOT: &str = "type = \"acacia.audio.audiosnapshot\"\nname = \"underwater\"\npriority = 3\nbus_volumes = [[\"Music\", -12.0]]\nfade_in_seconds = 0.25\nfade_out_seconds = 0.5\n";
const STATE_GROUP_PATH: &str = "assets/audio/combat.acaciadata";
const STATE_GROUP: &str = "type = \"acacia.audio.audiostategroup\"\nname = \"combat\"\ndefault_state = \"calm\"\n\n[[states]]\nname = \"calm\"\n\n[[states]]\nname = \"alert\"\nsnapshot = \"project://assets/audio/underwater.acaciadata\"\n";
pub(super) const MATERIAL_PATH: &str = "assets/audio/brick.acaciadata";
const MATERIAL: &str = "type = \"acacia.audio.audiosurfacematerial\"\nname = \"brick\"\nabsorption = [0.1, 0.2, 0.3]\n";
const PROFILE_PATH: &str = "assets/audio/speech.acaciadata";
const PROFILE: &str = "type = \"acacia.audio.audioconversionprofile\"\nname = \"speech\"\n\n[settings]\ncodec = \"Opus\"\nquality = 0.75\n";

/// A silent mono 16-bit clip the event documents can name.
fn wav() -> Vec<u8> {
    wav_of(64)
}

/// A silent mono 16-bit clip of `samples` at 48 kHz.
pub(super) fn wav_of(samples: u32) -> Vec<u8> {
    let data = samples * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&48_000u32.to_le_bytes());
    bytes.extend_from_slice(&96_000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    bytes.resize(bytes.len() + data as usize, 0);
    bytes
}

fn write_project(root: &std::path::Path) {
    write_documents(root);
    import_project(root);
}

/// The project's manifest, its clip and its documents, not yet imported.
pub(super) fn write_documents(root: &std::path::Path) {
    let write = |path: &str, bytes: &[u8]| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };
    write(
        "acacia.toml",
        b"[project]\nname = \"audio-documents\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\", \"acacia-audio\", \"acacia-graph\"]\n",
    );
    write("assets/step.wav", &wav());
    write(
        "assets/editor/AudioDocuments.html",
        MANAGED_DOCUMENT.as_bytes(),
    );
    write(MIXER_PATH, MIXER.as_bytes());
    for (path, text) in [
        (EVENT_PATH, EVENT),
        (SNAPSHOT_PATH, SNAPSHOT),
        (STATE_GROUP_PATH, STATE_GROUP),
        (MATERIAL_PATH, MATERIAL),
        (PROFILE_PATH, PROFILE),
    ] {
        write(path, text.as_bytes());
    }
}

pub(super) fn import_project(root: &std::path::Path) {
    let worker = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("the editor UI recipe supplies the fixture worker"),
    );
    let imports = acacia_import::ProjectImportService::open_with_worker(
        root,
        acacia_import::HostPluginRole::Client,
        &acacia_asset::ImportTarget::editor(),
        &worker,
    )
    .unwrap();
    imports.import_all().unwrap();
    imports.shutdown().unwrap();
}

/// The editor on a project of audio documents, with one window open in the
/// leaf that showed the viewport.
pub(super) struct Documents {
    pub(super) app: App,
    pub(super) thread: SessionThread,
    root: acacia_core::Entity,
    backend: Backend,
    pub(super) project: std::rc::Rc<tempfile::TempDir>,
    _build: tempfile::TempDir,
}

impl Documents {
    /// The window of `backend` that authors documents.
    fn open(backend: Backend) -> Self {
        let project = tempfile::tempdir().unwrap();
        write_project(project.path());
        let window = match backend {
            Backend::CoreClr => MANAGED_WINDOW,
            Backend::Rust => AUDIO_WINDOW,
        };
        Self::start(backend, std::rc::Rc::new(project), window, |_| {})
    }

    /// The package's window `window`, on a session `prepare` set up.
    pub(super) fn package_window(
        window: &'static str,
        prepare: impl FnOnce(&mut acacia_editor::session::EditorSession),
    ) -> Self {
        let project = tempfile::tempdir().unwrap();
        write_project(project.path());
        Self::start(Backend::Rust, std::rc::Rc::new(project), window, prepare)
    }

    /// The package's window `window` on a project holding what `write` adds,
    /// imported before the editor opens it, so no import runs behind the test.
    pub(super) fn window_on(window: &'static str, write: impl FnOnce(&std::path::Path)) -> Self {
        let project = tempfile::tempdir().unwrap();
        write_documents(project.path());
        write(project.path());
        import_project(project.path());
        Self::start(Backend::Rust, std::rc::Rc::new(project), window, |_| {})
    }

    fn start(
        backend: Backend,
        project: std::rc::Rc<tempfile::TempDir>,
        window: &'static str,
        prepare: impl FnOnce(&mut acacia_editor::session::EditorSession),
    ) -> Self {
        let managed_editor = managed_editor_dir();
        let build = tempfile::tempdir().unwrap();
        let assembly = matches!(backend, Backend::CoreClr).then(|| {
            build_fixture_assembly(
                &managed_editor,
                build.path(),
                &[("FixtureWindow.cs", MANAGED_SOURCE)],
            )
        });
        let (_, mut session) =
            acacia_editor_host::project_init::open_project(project.path()).unwrap();
        prepare(&mut session);
        let (mut app, thread, root) = match backend {
            Backend::CoreClr => service_fixture_with(session),
            Backend::Rust => linked_editor(session),
        };
        thread
            .handle()
            .with_services(move |services| {
                services
                    .reload_extensions(assembly.as_deref())
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            })
            .unwrap()
            .unwrap();
        run_until_idle(&mut app);
        show_window(&mut app, &thread, window);
        window_focus(&mut app, true);
        run_until_idle(&mut app);
        // A window presents from `on_update`, which only session frames run.
        thread.handle().run_frames(
            std::time::Duration::from_millis(2),
            std::task::Waker::noop().clone(),
        );
        Self {
            app,
            thread,
            root,
            backend,
            project,
            _build: build,
        }
    }

    /// The same project in a new editor, showing the window again.
    fn restart(
        self,
        window: &'static str,
        prepare: impl FnOnce(&mut acacia_editor::session::EditorSession),
    ) -> Self {
        let backend = self.backend;
        let project = self.project.clone();
        self.stop();
        Self::start(backend, project, window, prepare)
    }

    pub(super) fn stop(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }

    fn is_rust(&self) -> bool {
        matches!(self.backend, Backend::Rust)
    }

    fn file(&self, path: &str) -> std::path::PathBuf {
        self.project.path().join(path)
    }

    /// The file's text, or nothing when it does not exist.
    pub(super) fn disk(&self, path: &str) -> String {
        std::fs::read_to_string(self.file(path)).unwrap_or_default()
    }

    /// Change the file the way an editor outside this one would.
    pub(super) fn write_outside(&self, path: &str, text: &str) {
        std::fs::write(self.file(path), text).unwrap();
    }

    pub(super) fn canvas(&self, id: &str) -> Option<acacia_core::Entity> {
        self.app
            .world
            .resource::<UiDocumentStore>()
            .iter()
            .find(|(canvas, document)| {
                **canvas != self.root && document.element_handle(id).is_some()
            })
            .map(|(canvas, _)| *canvas)
    }

    pub(super) fn has(&self, id: &str) -> bool {
        self.canvas(id).is_some()
    }

    /// The text of the element `id`, or nothing when no window shows it.
    pub(super) fn shown(&self, id: &str) -> String {
        let Some(canvas) = self.canvas(id) else {
            return String::new();
        };
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        acacia_ui::presentation_text(document, document.element_handle(id).unwrap())
            .unwrap_or_default()
    }

    /// Run frames until `done`: window updates arrive on the plugin's clock.
    pub(super) fn settle(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = std::time::Instant::now();
        while !done(self) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(20),
                "{what}: status {:?}, diagnostics {:?}, source {:?}, console {:?}",
                self.shown(STATUS),
                self.shown(DIAGNOSTICS),
                self.shown(SOURCE),
                self.thread.handle().read().snapshot.console_entries
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.carry_declarations();
            run_until_idle(&mut self.app);
        }
        run_until_idle(&mut self.app);
    }

    /// Carry the session's declarations over to the shell, the way the app
    /// does with each frame: a panel the window loads reaches the shell by them.
    fn carry_declarations(&mut self) {
        let declarations = self
            .thread
            .handle()
            .with_services(|services| EditorDeclarationSnapshot::from_services(services))
            .unwrap();
        self.app
            .world
            .resource_mut::<EditorAuthoring>()
            .declarations = declarations;
    }

    pub(super) fn settle_status(&mut self, status: &str) {
        self.settle(&format!("the status reads {status}"), |editor| {
            editor.shown(STATUS) == status
        });
    }

    pub(super) fn settle_diagnostic(&mut self, part: &str) {
        self.settle(&format!("a diagnostic names {part}"), |editor| {
            editor.shown(DIAGNOSTICS).contains(part)
        });
    }

    fn settle_source(&mut self, text: &str) {
        self.settle(&format!("the source shows {text:?}"), |editor| {
            editor.shown(SOURCE) == text
        });
    }

    pub(super) fn type_into(&mut self, id: &str, value: &str) {
        let what = format!("{id} is shown");
        self.settle(&what, |editor| editor.has(id));
        let canvas = self.canvas(id).unwrap();
        let source = {
            let store = self.app.world.resource::<UiDocumentStore>();
            let document = store.get(canvas).unwrap();
            let element = document.element_handle(id).unwrap();
            acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
        };
        type_field(&mut self.app, canvas, &source, value);
    }

    /// The middle of the element `id`, which must have a size to press.
    pub(super) fn center(&self, id: &str) -> [f32; 2] {
        let canvas = self.canvas(id).unwrap();
        let store = self.app.world.resource::<UiDocumentStore>();
        let element = store.get(canvas).unwrap().element_handle(id).unwrap();
        self.center_of(canvas, element, id)
    }

    fn center_of(
        &self,
        canvas: acacia_core::Entity,
        element: acacia_ui_api::UiElementId,
        what: &str,
    ) -> [f32; 2] {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let rect =
            acacia_ui::presentation_element_rect(&self.app.world, document, element).unwrap();
        assert!(
            rect.width.get() > 0.0 && rect.height.get() > 0.0,
            "{what} has no size to click"
        );
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    }

    /// Bring the button `id` into view, clear of the scrollbars along the edges
    /// of the page it is on, and press it with the pointer.
    pub(super) fn click(&mut self, id: &str) {
        let what = format!("{id} is shown");
        self.settle(&what, |editor| editor.has(id));
        let canvas = self.canvas(id).unwrap();
        let element = {
            let store = self.app.world.resource::<UiDocumentStore>();
            store.get(canvas).unwrap().element_handle(id).unwrap()
        };
        self.press(canvas, element, id);
    }

    fn press(
        &mut self,
        canvas: acacia_core::Entity,
        element: acacia_ui_api::UiElementId,
        what: &str,
    ) {
        {
            let store = self.app.world.resource_mut::<UiDocumentStore>();
            let document = store.get_mut(canvas).unwrap();
            acacia_ui::try_presentation_scroll_into_view(
                document,
                None,
                canvas,
                element,
                acacia_ui_api::UiScrollAlignment::Center,
                acacia_ui_api::UiScrollAlignment::Nearest,
            )
            .unwrap();
        }
        run_until_idle(&mut self.app);
        let center = self.center_of(canvas, element, what);
        pointer_frame(&mut self.app, center, true);
        pointer_frame(&mut self.app, center, false);
        run_until_idle(&mut self.app);
    }

    /// Hand the asset at `path` to the window that opens its data type, the
    /// way opening it in the asset browser does.
    pub(super) fn open_asset(&mut self, path: &str) {
        let owned = path.to_string();
        let opened = self
            .thread
            .handle()
            .with_services(move |services| {
                let asset = services
                    .session()
                    .borrow()
                    .snapshot()
                    .assets
                    .iter()
                    .find(|asset| asset.path == owned)
                    .cloned()
                    .ok_or_else(|| format!("no asset at {owned}"))?;
                services.open_asset_in_extension_window(&asset)
            })
            .unwrap();
        assert_eq!(opened, Ok(true), "the window takes {path}");
        run_until_idle(&mut self.app);
    }

    /// The titles the document's panel picker lists, in its order.
    pub(super) fn panel_titles(&self) -> Vec<String> {
        let Some(canvas) = self.canvas(PANEL_PICKER) else {
            return Vec::new();
        };
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let picker = document.element_handle(PANEL_PICKER).unwrap();
        (0..)
            .map_while(|key| {
                let key = acacia_ui::UiSelectionKey::Integer(key);
                document.collection_item_handle(picker, &key, PANEL_OPTION)
            })
            .map(|option| acacia_ui::presentation_text(document, option).unwrap_or_default())
            .collect()
    }

    /// Where in its list the document's panel picker marks the current panel.
    pub(super) fn marked_panel(&self) -> Option<usize> {
        let canvas = self.canvas(PANEL_PICKER)?;
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let picker = document.element_handle(PANEL_PICKER)?;
        let marked = acacia_ui::presentation_selected_index(document, picker).unwrap()?;
        usize::try_from(marked).ok()
    }

    /// Choose the panel titled `title` from the document's picker, with the
    /// pointer: a press to open it, and a press on the name.
    pub(super) fn choose_panel(&mut self, title: &str) {
        let what = format!("the picker lists {title}");
        self.settle(&what, |editor| {
            editor.panel_titles().iter().any(|listed| listed == title)
        });
        let ending = format!(" - {title}");
        if self.shown(DOCUMENT_TITLE).ends_with(&ending) {
            return;
        }
        let at = self
            .panel_titles()
            .iter()
            .position(|listed| listed == title);
        self.click(PANEL_PICKER);
        let canvas = self.canvas(PANEL_PICKER).unwrap();
        let option = {
            let store = self.app.world.resource::<UiDocumentStore>();
            let document = store.get(canvas).unwrap();
            let picker = document.element_handle(PANEL_PICKER).unwrap();
            let key = acacia_ui::UiSelectionKey::Integer(at.unwrap() as i64);
            document
                .collection_item_handle(picker, &key, PANEL_OPTION)
                .unwrap()
        };
        self.press(canvas, option, title);
        let what = format!("the {title} panel mounts");
        self.settle(&what, |editor| {
            editor.shown(DOCUMENT_TITLE).ends_with(&ending)
        });
    }

    /// Go through the document's panels, from the one after the current, to
    /// the one that has `landmark`.
    pub(super) fn open_panel(&mut self, landmark: &str) {
        self.settle("a document panel shows", |editor| {
            editor.has(landmark) || !editor.panel_titles().is_empty()
        });
        if self.has(landmark) {
            return;
        }
        let titles = self.panel_titles();
        let next = self.marked_panel().map_or(0, |marked| marked + 1);
        for title in titles[next..].iter().chain(&titles[..next]) {
            self.choose_panel(title);
            if self.has(landmark) {
                return;
            }
        }
        panic!("no panel of this document has {landmark}");
    }

    /// Bring the document's source up. The package's window opens a document
    /// on its richest panel; the source panel is last.
    fn show_source(&mut self) {
        if !self.is_rust() {
            return;
        }
        self.open_panel(SOURCE);
        self.settle("the source panel shows", |editor| {
            !editor.shown(SOURCE).is_empty()
        });
    }

    pub(super) fn enter_play(&mut self) {
        self.thread
            .handle()
            .with_session(|session| {
                assert!(session.enter_play_mode().unwrap().is_success());
            })
            .unwrap();
        run_until_idle(&mut self.app);
    }

    pub(super) fn exit_play(&mut self) {
        self.thread
            .handle()
            .with_session(|session| {
                assert!(session.exit_play_mode().unwrap().is_success());
            })
            .unwrap();
        run_until_idle(&mut self.app);
    }

    /// Close the document, leaving the window on what it shows with none.
    fn close(&mut self) {
        self.click(CLOSE);
        self.settle("the document closes", |editor| {
            editor.shown(STATUS).is_empty()
        });
    }
}

/// Show `window` in the leaf that shows the viewport, the way the Window menu
/// does: the app carries the dock frames and declarations of each session
/// frame over to the shell, and this driver has no app.
fn show_window(app: &mut App, thread: &SessionThread, window: &'static str) {
    show_window_over(app, thread, "viewport", window);
}

/// Show the window in the leaf that shows `over`.
fn show_window_over(app: &mut App, thread: &SessionThread, over: &str, window: &'static str) {
    let declarations = thread
        .handle()
        .with_services(move |services| {
            services.dock().borrow_mut().open_or_select_panel(window);
            services.sync_extension_windows();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    let view = declarations
        .windows
        .iter()
        .find(|view| view.id == window)
        .cloned()
        .unwrap();
    assert_eq!(view.error, None);
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    let leaf = app
        .world
        .resource_mut::<EditorDock>()
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == over)
        .unwrap();
    leaf.selected_panel = window.into();
    leaf.selected_panel_known = false;
    run_until_idle(app);
}

/// An editor that runs its linked package editors, as a real editor does.
pub(super) fn linked_editor(
    session: acacia_editor::session::EditorSession,
) -> (App, SessionThread, acacia_core::Entity) {
    let thread = SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            renderers: VisibleRenderers {
                viewport: ViewportRenderer::new_without_gpu(1, 1),
                asset_preview: ViewportRenderer::new_without_gpu(1, 1),
                game_view: ViewportRenderer::new_without_gpu(1, 1),
            },
            thumbnail_renderer: ViewportRenderer::new_without_gpu(1, 1),
            logs,
        })
        .map(|services| {
            services.with_linked_editors(std::rc::Rc::new(
                acacia_editor_rs::LinkedEditorSession::default(),
            ))
        })
    })
    .unwrap();
    fixture_from(thread)
}
