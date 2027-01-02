//! Event panels driven as a deck drives them: made from their registration,
//! handed actions, and saving through the host's asset routes.

use acacia_audio::AudioEventDefinition;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::{DocumentSession, parse_document};

use crate::editor::{Action, Assets, Editor, act_on, panel};
use crate::event::event_template;

const ID: &str = "step";
const PATH: &str = "assets/audio/step.acaciadata";

fn step() -> Assets {
    Assets::default().with(ID, PATH, &event_template("step"))
}

/// Hand `actions` to a new panel `id` over the step event.
fn act(assets: &Assets, id: &'static str, actions: Vec<Action>) -> DocumentSession {
    let editor = Editor::over(assets).with_panel_window();
    editor.inside(move || {
        let mut document = DocumentSession::open_asset(ID, PATH).unwrap();
        act_on(&mut *panel(EVENT_DATA_TYPE, id), &mut document, &actions).unwrap();
        document
    })
}

fn saved(assets: &Assets) -> AudioEventDefinition {
    parse_document(&assets.text(ID)).unwrap()
}

#[test]
fn a_typed_priority_is_staged_on_the_event() {
    let assets = step();
    let document = act(
        &assets,
        "acacia-audio.event.general",
        vec![Action::typed("event-priority", "64")],
    );
    assert!(document.is_dirty(), "a typed field stages, unsaved");
    assert_eq!(
        document.read::<AudioEventDefinition>().unwrap().priority,
        acacia_audio::AudioPriority::new(64)
    );
}

#[test]
fn a_click_on_set_saves_the_parameter_typed() {
    let assets = step();
    let document = act(
        &assets,
        "acacia-audio.sync.parameters",
        vec![
            Action::typed("sync-parameter-name", "speed"),
            Action::clicked("sync-parameter-set"),
        ],
    );
    assert!(!document.is_dirty());
    let names: Vec<String> = saved(&assets).parameters.into_iter().map(|known| known.name).collect();
    assert_eq!(names, ["speed"]);
}

#[test]
fn a_click_on_add_saves_a_new_modulator() {
    let assets = step();
    let before = saved(&assets).modulators.len();
    act(
        &assets,
        "acacia-audio.sync.modulators",
        vec![Action::clicked("sync-modulator-add")],
    );
    assert_eq!(saved(&assets).modulators.len(), before + 1);
}

/// An automation added while the list cannot show is still the panel's row,
/// so Remove takes away the automation just added.
#[test]
fn remove_takes_away_an_automation_added_while_the_list_could_not_show() {
    const AUTOMATION: &str = "acacia-audio.sync.automation";
    let assets = step();
    let before = saved(&assets).automation;
    let editor = Editor::over(&assets).with_panel_window();
    let held = editor.inside(|| {
        let mut document = DocumentSession::open_asset(ID, PATH).unwrap();
        let mut automation = panel(EVENT_DATA_TYPE, AUTOMATION);
        let typed = [
            Action::typed("sync-automation-parameter", "Distance"),
            Action::typed("sync-automation-target", "volume"),
        ];
        act_on(&mut *automation, &mut document, &typed).unwrap();
        (document, automation)
    });
    editor.refuse_text(Some("sync-automation-list"));
    let (held, added) = editor.inside(move || {
        let (mut document, mut automation) = held;
        let added = act_on(
            &mut *automation,
            &mut document,
            &[Action::clicked("sync-automation-add")],
        );
        ((document, automation), added)
    });
    assert!(matches!(
        added,
        Err(acacia_audio_session_editor::document::PanelError::EditorDom(
            acacia_editor_rs::EditorDomError::EditorContext(
                acacia_editor_rs::EditorContextError::HostRejected { ref message, .. }
            )
        )) if message == "The presentation cannot show 'sync-automation-list'"
    ));
    assert_eq!(saved(&assets).automation.len(), before.len() + 1, "the add saved");
    editor.refuse_text(None);
    editor.inside(move || {
        let (mut document, mut automation) = held;
        act_on(
            &mut *automation,
            &mut document,
            &[Action::clicked("sync-automation-remove")],
        )
        .unwrap();
    });
    assert_eq!(saved(&assets).automation, before);
}

mod window_tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use acacia_editor_protocol::routes::api;
    use acacia_editor_rs::{Value, json};

    use super::{ID, PATH};
    use crate::editor::{Assets, Editor};
    use crate::event::event_template;

    fn host(undo_calls: &Rc<Cell<u32>>) -> Editor {
        let assets = Assets::default().with(ID, PATH, &event_template("step"));
        let undo = Rc::clone(undo_calls);
        Editor::new(move |route, arguments| {
            if let Some(answer) = assets.answer(route, arguments) {
                return answer;
            }
            match route {
                api::EDITOR_SESSION_UNDO_UNDO => {
                    undo.set(undo.get() + 1);
                    Ok(Value::Null)
                }
                api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => Ok(json!({ "playing": false })),
                _ => Err(format!("No route '{route}'")),
            }
        })
        .with_presenting()
    }

    fn open_and_update(editor: &Editor, window: &str) {
        editor.call("windowOpen", json!(window));
        editor.call("windowVisibility", json!([window]));
        editor.call("windowPresent", json!({ window: 1 }));
        editor.call("windowUpdate", json!(0.0));
        editor.call("windowUpdate", json!(200.0));
    }

    #[test]
    fn delivery_window_create_button_and_update() {
        let editor = host(&Rc::new(Cell::new(0)));
        let window = "acacia-audio.delivery";
        open_and_update(&editor, window);

        editor.click(window, "delivery-new-profile");
        assert!(
            editor.shown("delivery-status").is_some_and(|status| !status.is_empty()),
            "create_button writes validation status to delivery-status"
        );

        editor.set_ready(false);
        editor.call("windowAssetOpened", json!({ "id": window, "asset": ID, "path": PATH }));
        assert_eq!(editor.shown("audio-doc-status"), None);
        editor.set_ready(true);
        editor.call("windowUpdate", json!(400.0));
        assert_eq!(editor.shown("audio-doc-status").as_deref(), Some("Saved"));
    }

    #[test]
    fn banks_window_presents_groups_and_live_line() {
        let editor = host(&Rc::new(Cell::new(0))).with_file("test-project.acaprj", "");
        open_and_update(&editor, "acacia-audio.banks");
        assert!(
            editor.shown("banks-groups").is_some(),
            "present populates the groups element"
        );
        assert_eq!(editor.shown("banks-live").as_deref(), Some("No game is playing."));
    }

    #[test]
    fn sync_manager_window_creates_gui_shows_list_and_runs_buttons() {
        let undo_calls = Rc::new(Cell::new(0_u32));
        let editor = host(&undo_calls);
        let window = "acacia-audio.sync.game-syncs";
        open_and_update(&editor, window);
        let snapshot = editor.call("windowSnapshot", Value::Null);
        assert_eq!(
            snapshot["open"][window]["document"].as_str(),
            Some("package://acacia-audio/sync/game_syncs.html")
        );
        assert!(
            editor.shown("sync-manager-list").is_some(),
            "on_update and show populate sync-manager-list via set_shown"
        );
        assert_eq!(editor.shown("sync-manager-status").as_deref(), Some(""));

        editor.click(window, "sync-manager-undo");
        assert_eq!(undo_calls.get(), 1);
        assert_eq!(editor.shown("sync-manager-status").as_deref(), Some("Undone."));

        editor.refuse_text(Some("sync-manager-status"));
        editor.click(window, "sync-manager-undo");
        let failures = editor.call("windowSnapshot", Value::Null)["failures"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(!failures.is_empty(), "set_shown error surfaces through window action");
    }
}
