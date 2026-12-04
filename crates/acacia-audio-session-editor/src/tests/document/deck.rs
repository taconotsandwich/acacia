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
        self.deck.attach(gui, None, |window| &mut window.deck)?;
        self.deck.open_asset(gui, ID, PATH)?;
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
