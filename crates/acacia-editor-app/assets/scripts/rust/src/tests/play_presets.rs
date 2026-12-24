//! The numbers of a package's preset in the menu of Play's plans. A preset is
//! registered for the whole process, so these tests are not beside those of
//! the editor, which open projects that offer one plan.

use std::path::Path;

use acacia_app::App;
use acacia_editor::package::{PlayPreset, PresetCount};
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorState;
use acacia_editor_host::session_thread::SessionThread;
use acacia_project::play_plan::PlayPlan;
use acacia_ui_mount::{UIDocumentStore, UISelectionKey};
use acacia_window::{PRIMARY_WINDOW_ID, WindowEvent, WindowEventKind, WindowInputFrames, WindowTextEvent};

use super::*;

#[path = "../../../../../src/tests/editor_driver.rs"]
#[allow(dead_code)]
mod support;
use support::{click_at, pointer_frame, run_until_idle, service_fixture_with};

/// A preset that never uses bots.
const MATCH: PlayPreset = PlayPreset {
    package: "acacia-http",
    name: "match",
    counts: PresetCounts {
        servers: PresetCount { default: 0, limit: 1 },
        clients: PresetCount { default: 2, limit: 3 },
        bots: PresetCount { default: 0, limit: 0 },
    },
    plan: no_plan,
};

fn no_plan(_project: &Path, _counts: PresetCounts<u16>) -> Result<PlayPlan, Box<dyn std::error::Error + Send + Sync>> {
    Err("these tests start no game".into())
}

pub(crate) fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        crate::register(registry);
        registry.add(MATCH);
    });
}

/// The editor with a project that wrote no plan and enables the package of the
/// preset.
struct Editor {
    _project: tempfile::TempDir,
    app: App,
    thread: SessionThread,
    canvas: Entity,
}

impl Editor {
    fn open() -> Self {
        initialize_editor_registry();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("acacia.toml"),
            format!(
                "[project]\nname = \"presets\"\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [{:?}]\n",
                MATCH.package
            ),
        )
        .unwrap();
        let mut state = EditorState::default();
        state.set_project("Presets", project.path().display().to_string(), "Loaded");
        state.new_world("assets/worlds/main.acacia");
        let (app, thread, canvas) = service_fixture_with(EditorSession::from_state(state));
        let mut editor = Self {
            _project: project,
            app,
            thread,
            canvas,
        };
        run_until_idle(&mut editor.app);
        editor
    }

    /// The editor with the menu open and the preset chosen in it.
    fn with_preset() -> Self {
        let mut editor = Self::open();
        editor.press("world-transport-plan");
        editor.press_plan("match");
        editor
    }

    fn element(&self, id: &str) -> Entity {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        document.element_handle(&self.app.world, id).unwrap()
    }

    fn center(&self, element: Entity) -> [f32; 2] {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&self.app.world, document, element).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    }

    fn press(&mut self, id: &str) {
        let point = self.center(self.element(id));
        click_at(&mut self.app, point);
    }

    fn press_plan(&mut self, plan: &str) {
        let list = self.element("play-plan-options");
        let option = {
            let store = self.app.world.resource::<UIDocumentStore>();
            let key = UISelectionKey::Text(plan.into());
            let document = store.get(self.canvas).unwrap();
            document
                .collection_item_handle(&self.app.world, list, &key, "play-plan-option")
                .unwrap()
        };
        let point = self.center(option);
        click_at(&mut self.app, point);
    }

    fn send(&mut self, events: impl IntoIterator<Item = WindowEventKind>) {
        let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for kind in events {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind,
            });
        }
        run_until_idle(&mut self.app);
    }

    fn key(&mut self, name: &str) {
        self.send([true, false].map(|pressed| WindowEventKind::KeyboardInput {
            control_path: format!("Keyboard/{name}"),
            pressed,
        }));
    }

    /// Type `words` over the one digit the field `id` shows.
    fn type_over(&mut self, id: &str, words: &str) {
        self.press(id);
        self.key("End");
        self.key("Backspace");
        self.send([WindowEventKind::Text(WindowTextEvent::Committed(words.to_owned()))]);
        assert_eq!(self.text(id), words);
    }

    fn text(&self, id: &str) -> String {
        let element = self.element(id);
        let store = self.app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_text(&self.app.world, store.get(self.canvas).unwrap(), element).unwrap()
    }

    fn is_shown(&self, id: &str) -> bool {
        let element = self.element(id);
        let store = self.app.world.resource::<UIDocumentStore>();
        !acacia_ui_mount::presentation_hidden(&self.app.world, store.get(self.canvas).unwrap(), element).unwrap()
    }

    fn is_open(&self, popup: &str) -> bool {
        let popup = self.element(popup);
        let store = self.app.world.resource::<UIDocumentStore>();
        let views = acacia_ui_mount::UIWorldViews::new(&self.app.world);
        views.tree(store.get(self.canvas).unwrap()).is_open_popup(popup)
    }

    fn focused(&self) -> Option<Entity> {
        let store = self.app.world.resource::<UIDocumentStore>();
        store.get(self.canvas).unwrap().focused_node
    }

    /// The servers, clients and bots the session holds for the preset.
    fn counts(&self) -> [u16; 3] {
        let plans = self.thread.handle().read().snapshot.play_plans.clone();
        let preset = plans.options.iter().find(|plan| plan.name == "match").unwrap();
        let counts = preset.counts.unwrap();
        [counts.servers, counts.clients, counts.bots].map(|count| count.value)
    }

    fn chosen(&self) -> String {
        self.thread.handle().read().snapshot.play_plans.chosen.clone()
    }

    fn stop(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }
}

#[test]
fn a_chosen_preset_shows_its_numbers_in_the_open_menu() {
    let mut editor = Editor::open();
    assert!(editor.is_shown("world-transport-plan"), "a preset is a second plan");
    editor.press("world-transport-plan");
    for count in ["servers", "clients", "bots"] {
        assert!(!editor.is_shown(&format!("play-plan-{count}-row")), "{count}");
    }

    editor.press_plan("match");

    assert_eq!(editor.chosen(), "match");
    assert!(editor.is_open("play-plan-popup"));
    assert_eq!(editor.text("world-transport-plan-name"), "match");
    assert_eq!(
        ["servers", "clients"].map(|count| {
            let field = format!("play-plan-{count}");
            assert!(editor.is_shown(&format!("{field}-row")), "{count}");
            (editor.text(&field), editor.text(&format!("{field}-limit")))
        }),
        [("0", "max 1"), ("2", "max 3")].map(|(value, limit)| (value.to_owned(), limit.to_owned()))
    );
    assert!(!editor.is_shown("play-plan-bots-row"), "the preset never uses bots");
    let limit = editor.center(editor.element("play-plan-clients-limit"));
    pointer_frame(&mut editor.app, limit, false);
    run_until_idle(&mut editor.app);
    assert!(editor.is_open("play-plan-clients-tip"));

    editor.press_plan("Client");

    assert_eq!(editor.chosen(), "Client");
    assert!(!editor.is_open("play-plan-popup"));
    editor.stop();
}

#[test]
fn a_typed_number_keeps_to_the_limit_and_to_whole_games() {
    let mut editor = Editor::with_preset();

    editor.type_over("play-plan-clients", "9");
    editor.key("Enter");
    assert_eq!(editor.counts(), [0, 3, 0]);
    assert_eq!(editor.text("play-plan-clients"), "3");

    editor.type_over("play-plan-clients", "1.6");
    editor.key("Enter");
    assert_eq!(editor.counts(), [0, 2, 0]);
    assert_eq!(
        editor.text("play-plan-clients"),
        "2",
        "the field shows the session's number"
    );
    assert!(editor.is_open("play-plan-popup"));
    editor.stop();
}

#[test]
fn each_number_is_set_with_the_keyboard_alone() {
    let mut editor = Editor::with_preset();

    editor.key("Tab");
    assert_eq!(editor.focused(), Some(editor.element("play-plan-servers")));
    editor.key("ArrowUp");
    assert_eq!(editor.counts(), [1, 2, 0]);
    editor.key("ArrowUp");
    assert_eq!(editor.counts(), [1, 2, 0], "one server is the most");

    editor.key("Tab");
    assert_eq!(editor.focused(), Some(editor.element("play-plan-clients")));
    editor.key("ArrowDown");
    assert_eq!(editor.counts(), [1, 1, 0]);
    assert_eq!(editor.text("play-plan-clients"), "1");
    editor.stop();
}

#[test]
fn a_number_typed_before_a_press_elsewhere_counts() {
    let mut editor = Editor::with_preset();

    editor.type_over("play-plan-clients", "1");
    editor.press("status");

    assert!(!editor.is_open("play-plan-popup"));
    assert_eq!(editor.counts(), [0, 1, 0]);
    editor.stop();
}

#[test]
fn escape_in_a_number_closes_the_menu_and_drops_what_was_typed() {
    let mut editor = Editor::with_preset();

    editor.type_over("play-plan-clients", "1");
    editor.key("Escape");

    assert!(!editor.is_open("play-plan-popup"));
    assert_eq!(editor.counts(), [0, 2, 0]);
    editor.press("world-transport-plan");
    assert!(editor.is_open("play-plan-popup"));
    assert_eq!(editor.text("play-plan-clients"), "2");
    editor.stop();
}
