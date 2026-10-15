//! Typing into the editor's text fields while the window draws slowly, as a
//! software-rendered window does: the first key wakes the window, and whatever
//! is typed while that frame is drawn reaches the editor together in the next.

use super::*;
use acacia_window::{WindowEvent, WindowEventKind, WindowInputFrames, WindowTextEvent};

/// One report a platform frame carries.
enum Report {
    Text(String),
    Down(String),
    Up(String),
}

/// What `xdotool type` reports for `text`: each character's text and its key
/// going down, then the key coming up, a capital inside a Shift press.
fn typing(text: &str) -> Vec<Report> {
    let mut reports = Vec::new();
    for letter in text.chars() {
        let key = match letter {
            ' ' => "Space".to_owned(),
            letter => letter.to_ascii_uppercase().to_string(),
        };
        let shifted = letter.is_ascii_uppercase();
        if shifted {
            reports.push(Report::Down("LeftShift".to_owned()));
        }
        reports.push(Report::Text(letter.to_string()));
        reports.push(Report::Down(key.clone()));
        reports.push(Report::Up(key));
        if shifted {
            reports.push(Report::Up("LeftShift".to_owned()));
        }
    }
    reports
}

/// Pressing `key` and letting it go with `held` down around it, as
/// `xdotool key` does. A chord commits no text.
fn chord(held: &[&str], key: &str) -> Vec<Report> {
    let mut reports: Vec<Report> = held
        .iter()
        .map(|name| Report::Down((*name).to_owned()))
        .collect();
    reports.push(Report::Down(key.to_owned()));
    reports.push(Report::Up(key.to_owned()));
    reports.extend(held.iter().rev().map(|name| Report::Up((*name).to_owned())));
    reports
}

fn tap(key: &str) -> Vec<Report> {
    chord(&[], key)
}

/// One platform frame carrying every report in `groups`, in order, routed as
/// the host routes it: menu shortcuts first, then one update.
fn frame(app: &mut App, groups: &[Vec<Report>]) {
    let input = {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for report in groups.iter().flatten() {
            let kind = match report {
                Report::Text(text) => {
                    WindowEventKind::Text(WindowTextEvent::Committed(text.clone()))
                }
                Report::Down(key) | Report::Up(key) => WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{key}"),
                    pressed: matches!(report, Report::Down(_)),
                },
            };
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind,
            });
        }
        frames.get(PRIMARY_WINDOW_ID).cloned()
    };
    if let Some(input) = input {
        let text_focused = app
            .world
            .resource::<Windows>()
            .get(PRIMARY_WINDOW_ID)
            .is_some_and(|state| state.text_input_enabled);
        app.world
            .resource_mut::<acacia_window::WindowMenus>()
            .route_shortcut(&input, text_focused, false);
    }
    app.update();
}

/// Click the field `id`, type `first` in the frame the first key wakes the
/// window for and `rest` in the frame after it, and read what the field holds
/// once the editor has settled. A New Project field is typed into with File >
/// New Project open.
fn typed_in(id: &str, first: &[Vec<Report>], rest: &[Vec<Report>]) -> String {
    let (mut app, thread, entity) = typed(id, first, rest);
    let text = text(&app, entity, id);
    app.shutdown().unwrap();
    thread.stop().unwrap();
    text
}

fn text(app: &App, entity: acacia_core::Entity, id: &str) -> String {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui::presentation_text(document, document.element_handle(id).unwrap()).unwrap()
}

fn typed(
    id: &str,
    first: &[Vec<Report>],
    rest: &[Vec<Report>],
) -> (App, SessionThread, acacia_core::Entity) {
    let (mut app, thread, entity) = fixture();
    if id.starts_with("new-project-") {
        menus::open(&mut app, entity, "menu-file");
        let point = menus::point(&app, entity, "menu-file", Some("new-project"));
        click_at(&mut app, point);
    }
    let point = menus::point(&app, entity, id, None);
    click_at(&mut app, point);
    // The platform turns text input on at the start of the frame after the
    // click, which a window still drawing the click has the first key for.
    text_input(&mut app, true);
    frame(&mut app, first);
    frame(&mut app, rest);
    app.world.resource_mut::<WindowInputFrames>().begin_frame();
    settle(&mut app);
    (app, thread, entity)
}

#[test]
fn select_all_typed_between_letters_in_one_frame_takes_in_the_letters_before_it() {
    let rest = [typing("bc"), chord(&["LeftCtrl"], "A"), typing("x")];
    for id in ["hierarchy-filter", "new-project-name"] {
        assert_eq!(typed_in(id, &[typing("a")], &rest), "x", "{id}");
    }
}

#[test]
fn home_typed_between_letters_in_one_frame_puts_the_next_letter_first() {
    let rest = [typing("b"), tap("End"), tap("Home"), typing("c")];
    for id in ["hierarchy-filter", "new-project-name"] {
        assert_eq!(typed_in(id, &[typing("a")], &rest), "cab", "{id}");
    }
}

#[test]
fn the_first_letter_typed_into_the_new_project_name_stays() {
    let typed = typed_in("new-project-name", &[typing("B")], &[typing("ad Name")]);
    assert_eq!(typed, "Bad Name");
}

/// Slint's New Project fields are `FlatField`s bound to the draft their
/// typing edits at once (`new_project_dialog.slint` 65-99): Escape puts back
/// the text the draft holds and lets go of the keyboard
/// (`flat_field.slint` 115-125), and the dialog, which has no Escape of its
/// own, stays open.
#[test]
fn escape_in_a_new_project_field_keeps_its_text_and_the_dialog_and_drops_focus() {
    for id in ["new-project-name", "new-project-location"] {
        let (mut app, thread, entity) = typed(id, &[typing("a")], &[typing("bc")]);
        let before = text(&app, entity, id);
        assert!(before.contains("abc"), "{id}: {before}");
        let field = {
            let store = app.world.resource::<UiDocumentStore>();
            let document = store.get(entity).unwrap();
            document.resolve(document.element_handle(id).unwrap()).ok()
        };
        assert_eq!(menu_keys::focused(&app, entity), field, "{id}");
        frame(&mut app, &[tap("Escape")]);
        app.world.resource_mut::<WindowInputFrames>().begin_frame();
        settle(&mut app);
        assert_eq!(text(&app, entity, id), before, "{id}");
        assert!(
            app.world
                .resource::<acacia_editor_ui::platform::EditorPlatform>()
                .new_project
                .open,
            "{id}: the dialog stays open"
        );
        assert_eq!(menu_keys::focused(&app, entity), None, "{id}");
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }
}
