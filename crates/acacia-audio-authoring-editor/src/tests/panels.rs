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
    assert_eq!(document.read::<AudioEventDefinition>().unwrap().priority, 64);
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
    assert_eq!(
        added,
        Err("The presentation cannot show 'sync-automation-list'".to_string())
    );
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
