//! A document's panels are chosen by name, from the picker its chrome carries.

use super::*;
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::panels_for;

fn event_titles() -> Vec<String> {
    panels_for(EVENT_DATA_TYPE)
        .iter()
        .map(|panel| panel.title.to_owned())
        .collect()
}

#[test]
fn the_picker_lists_marks_and_mounts_every_panel_of_an_event() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);
    editor.open_asset(EVENT_PATH);
    let panels = panels_for(EVENT_DATA_TYPE);
    let titles = event_titles();
    editor.settle("the picker lists the panels", |editor| {
        !editor.panel_titles().is_empty()
    });
    assert_eq!(editor.panel_titles(), titles);
    assert_eq!(editor.marked_panel(), Some(0));

    // The last panel is one choice away from the first, with nothing between.
    let last = panels.len() - 1;
    editor.choose_panel(panels[last].title);
    assert!(editor.has(panels[last].landmark), "{}", panels[last].title);
    assert_eq!(editor.marked_panel(), Some(last));

    // Every panel can be reached, and each lists them all.
    for (at, panel) in panels.iter().enumerate() {
        editor.choose_panel(panel.title);
        assert!(editor.has(panel.landmark), "{}", panel.title);
        assert_eq!(editor.panel_titles(), titles, "on {}", panel.title);
        assert_eq!(editor.marked_panel(), Some(at), "on {}", panel.title);
    }
    assert_eq!(editor.disk(EVENT_PATH), EVENT);
    editor.stop();
}

#[test]
fn an_unsaved_edit_survives_moving_to_another_panel_and_back() {
    let _turn = managed_session_turn();
    let mut editor = Documents::open(Backend::Rust);
    editor.open_asset(EVENT_PATH);
    let first = panels_for(EVENT_DATA_TYPE)[0];
    editor.settle("the panel presents the event", |editor| {
        editor.shown("event-priority") == "128"
    });

    editor.type_into("event-priority", "200");
    editor.settle_status("Unsaved changes");

    editor.choose_panel("Source");
    editor.settle("the source holds the edit", |editor| {
        editor.shown(SOURCE).contains("priority = 200")
    });
    editor.settle_status("Unsaved changes");

    editor.choose_panel(first.title);
    editor.settle("the panel holds the edit", |editor| {
        editor.shown("event-priority") == "200"
    });
    editor.settle_status("Unsaved changes");
    assert_eq!(editor.disk(EVENT_PATH), EVENT);

    editor.click(SAVE);
    editor.settle_status("Saved");
    assert!(editor.disk(EVENT_PATH).contains("priority = 200"));
    editor.stop();
}
