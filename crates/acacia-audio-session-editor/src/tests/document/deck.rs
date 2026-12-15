use std::cell::RefCell;

use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{Value, editor_window, json};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};

use super::*;
use crate::tests::Editor;

const WINDOW: &str = "tests.audio-session-editor.deck";
const PROBE: &str = "tests-deck-probe";
const ID: &str = "step";
const PATH: &str = "assets/audio/step.acaciadata";
const STEP: &str = "type = \"acacia.audio.audioevent\"\nname = \"step\"\n";
const RUN: &str = "type = \"acacia.audio.audioevent\"\nname = \"run\"\n";

thread_local! {
    /// Whether the deck held an unsaved edit when the probe was clicked.
    static DIRTY: Cell<Option<bool>> = const { Cell::new(None) };
}

/// The text and revision of the asset at [`PATH`].
type Source = Rc<RefCell<(&'static str, &'static str)>>;

fn editor(source: &Source) -> Editor {
    let source = Rc::clone(source);
    Editor::new(move |route, _| {
        let (text, revision) = *source.borrow();
        match route {
            api::ASSETS_EDITOR_ASSETS_READ_BYTES => Ok(json!(BASE64.encode(text))),
            api::ASSETS_EDITOR_ASSETS_GET_SOURCE_REVISION => Ok(json!(revision)),
            _ => Err(format!("No route '{route}' in this editor")),
        }
    })
}

/// A window showing the asset at [`PATH`] with an unsaved edit over it.
#[derive(Default)]
struct DeckWindow {
    deck: DocumentDeck,
}

#[editor_window(id = "tests.audio-session-editor.deck")]
impl EditorWindow for DeckWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        self.deck
            .attach(gui, None, |window| &mut window.deck)
            .map_err(|error| error.to_string())?;
        self.deck.open_asset(gui, ID, PATH).map_err(|error| error.to_string())?;
        if let Some(session) = &mut self.deck.session {
            session.set_text(RUN.into());
        }
        gui.on_action(PROBE, |window, _, _| {
            DIRTY.set(Some(window.deck.is_dirty()));
            Ok(())
        })
    }
}

#[test]
fn a_click_on_undo_takes_back_the_unsaved_edit() {
    let source = Rc::new(RefCell::new((STEP, "r1")));
    let editor = editor(&source);
    editor.call("windowOpen", json!(WINDOW));
    assert_eq!(
        editor.call("windowSnapshot", Value::Null)["open"][WINDOW]["document"],
        "package://acacia-audio/document/source.html"
    );
    let click = UiEventId::Click.at(UiEventPhase::End);

    // A press that ends is not a click: the pointer may have left the button.
    editor.act(
        WINDOW,
        &[(UiEventId::Press.at(UiEventPhase::End), UNDO), (click, PROBE)],
    );
    assert_eq!(DIRTY.take(), Some(true));

    editor.act(WINDOW, &[(click, UNDO), (click, PROBE)]);
    assert_eq!(DIRTY.take(), Some(false));
    assert_eq!(editor.call("windowSnapshot", Value::Null)["failures"], json!([]));
    // The edit was never saved, so undoing it steps no history back.
    assert_eq!(
        editor.routes(),
        [
            api::ASSETS_EDITOR_ASSETS_READ_BYTES,
            api::ASSETS_EDITOR_ASSETS_GET_SOURCE_REVISION
        ]
    );
}

#[test]
fn a_document_the_project_moved_on_is_read_again() {
    let source = Rc::new(RefCell::new((STEP, "r1")));
    let editor = editor(&source);
    let (text, pending) = editor.inside(move || {
        let mut deck = DocumentDeck {
            session: Some(DocumentSession::open_asset(ID, PATH).unwrap()),
            ..DocumentDeck::default()
        };
        *source.borrow_mut() = (RUN, "r2");
        deck.sync();
        (deck.session().unwrap().text().to_owned(), deck.pending)
    });
    assert_eq!(text, RUN);
    assert!(pending, "The panel is to show the text read again");
}

mod deck_edges {
    use super::*;
    use crate::catalog::EVENT_DATA_TYPE;
    use crate::tests::{Action, Assets, Editor};
    use acacia_editor_rs::ui::presentation::UiActionEvent as PresentedActionEvent;
    use acacia_editor_rs::{EditorGui, EditorWindow, WindowHandle, editor_window, json};

    const EDGE_WINDOW: &str = "tests.audio-session-editor.deck-edge";
    const HUB_BTN: &str = "tests-hub-btn";
    const HUB_STATUS: &str = "tests-hub-status";
    const POLL_ID: &str = "tests-poll-id";

    thread_local! {
        static EDGE_GUI: RefCell<Option<EditorGui<EdgeDeckWindow>>> = const { RefCell::new(None) };
        static HUB_RAN: Cell<bool> = const { Cell::new(false) };
        static EDGE_DIRTY: Cell<Option<bool>> = const { Cell::new(None) };
    }

    #[derive(Default)]
    struct EdgeDeckWindow {
        deck: DocumentDeck,
    }

    #[editor_window(id = "tests.audio-session-editor.deck-edge")]
    impl EditorWindow for EdgeDeckWindow {
        fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
            EDGE_GUI.set(Some(gui.clone()));
            self.deck
                .attach(gui, None, |window| &mut window.deck)
                .map_err(|error| error.to_string())?;
            self.deck.open_asset(gui, ID, PATH).map_err(|error| error.to_string())?;
            DocumentDeck::on_hub_button(gui, HUB_BTN, HUB_STATUS, |_, _| -> Result<(), DocumentError> {
                HUB_RAN.set(true);
                Ok(())
            })
            .map_err(|error| error.to_string())?;
            gui.on_action(PROBE, |window, _, _| {
                EDGE_DIRTY.set(Some(window.deck.is_dirty()));
                Ok(())
            })
        }

        fn on_update(&mut self, window: &WindowHandle) -> Result<(), String> {
            let Some(gui) = EDGE_GUI.with(|kept| kept.borrow().clone()) else {
                return Ok(());
            };
            self.deck.update(&gui, window).map_err(|error| error.to_string())
        }
    }

    struct PollPanel {
        news: Option<(&'static str, String)>,
    }

    impl AudioPanel for PollPanel {
        fn present(&mut self, _host: &mut PanelHost<'_>) -> Result<(), crate::document::PanelError> {
            Ok(())
        }
        fn action(
            &mut self,
            _host: &mut PanelHost<'_>,
            _action: PresentedActionEvent<'_>,
        ) -> Result<(), crate::document::PanelError> {
            Ok(())
        }
        fn poll(&mut self) -> Option<(&'static str, String)> {
            self.news.take()
        }
    }

    static OTHER_PANEL: PanelRegistration = PanelRegistration {
        id: "tests.audio-session-editor.other-panel",
        title: "Other",
        data_type: EVENT_DATA_TYPE,
        document: "package://acacia-audio/document/source.html",
        landmark: "audio-source-text",
        order: 999,
        actions: &[],
        make: || Box::new(PollPanel { news: None }),
    };

    #[test]
    fn deck_hub_panel_action_and_retired_gui_errors() {
        let host = Editor::over(&Assets::default().with(ID, PATH, STEP)).with_presenting();
        HUB_RAN.set(false);
        EDGE_DIRTY.set(None);
        host.call("windowOpen", json!(EDGE_WINDOW));
        host.call("windowVisibility", json!([EDGE_WINDOW]));
        host.call("windowPresent", json!({ EDGE_WINDOW: 1 }));
        host.call("windowUpdate", json!(0.0));
        host.call("windowUpdate", json!(200.0));
        assert_eq!(host.shown(STATUS).as_deref(), Some("Saved"));

        host.click(EDGE_WINDOW, HUB_BTN);
        host.type_text(EDGE_WINDOW, "audio-source-text", RUN);
        host.click(EDGE_WINDOW, PROBE);
        assert!(HUB_RAN.get());
        assert_eq!(EDGE_DIRTY.take(), Some(true));
        assert_eq!(host.shown(STATUS).as_deref(), Some("Unsaved changes"));

        let retired_gui = EDGE_GUI.with(|kept| kept.borrow().clone()).unwrap();
        host.call("windowRetire", json!(EDGE_WINDOW));

        assert!(
            DocumentDeck::on_hub_button(&retired_gui, HUB_BTN, HUB_STATUS, |_, _| -> Result<(), DocumentError> {
                Ok(())
            })
            .is_err(),
            "retired gui rejects hub button registration"
        );

        EDGE_GUI.with(|kept| kept.borrow_mut().take());
        drop(host);

        let source = Rc::new(RefCell::new((STEP, "r1")));
        let editor = editor(&source);
        let handle = retired_gui.window().clone();
        editor.inside(move || {
            let mut deck = DocumentDeck {
                session: Some(DocumentSession::open_asset(ID, PATH).unwrap()),
                mounted: Some(Mounted {
                    registration: panels_for(EVENT_DATA_TYPE)[0],
                    panel: Box::new(PollPanel { news: None }),
                }),
                pending: true,
                stale_chrome: false,
                ..DocumentDeck::default()
            };
            assert!(deck.presentation(&retired_gui).is_err());
            assert!(deck.present(&retired_gui).is_err());
            assert!(deck.update(&retired_gui, &handle).is_err());

            deck.pending = false;
            deck.stale_chrome = true;
            assert!(deck.update(&retired_gui, &handle).is_err());

            deck.stale_chrome = false;
            deck.mounted = Some(Mounted {
                registration: panels_for(EVENT_DATA_TYPE)[0],
                panel: Box::new(PollPanel {
                    news: Some((POLL_ID, "polled".into())),
                }),
            });
            assert!(deck.poll_panel(&retired_gui).is_err());

            deck.mounted = Some(Mounted {
                registration: panels_for(EVENT_DATA_TYPE)[0],
                panel: Box::new(PollPanel {
                    news: Some((POLL_ID, "polled".into())),
                }),
            });
            assert!(deck.update(&retired_gui, &handle).is_err());

            deck.mounted = Some(Mounted {
                registration: &OTHER_PANEL,
                panel: Box::new(PollPanel { news: None }),
            });
            assert!(deck.choose_panel(&retired_gui, 0).is_err());

            deck.pending = false;
            let action = Action::typed("audio-source-text", RUN);
            assert!(deck.panel_action(&retired_gui, action.event()).is_err());
        });
    }
}
