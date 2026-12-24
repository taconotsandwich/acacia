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
            letter => format!("Key{}", letter.to_ascii_uppercase()),
        };
        let shifted = letter.is_ascii_uppercase();
        if shifted {
            reports.push(Report::Down("ShiftLeft".to_owned()));
        }
        reports.push(Report::Text(letter.to_string()));
        reports.push(Report::Down(key.clone()));
        reports.push(Report::Up(key));
        if shifted {
            reports.push(Report::Up("ShiftLeft".to_owned()));
        }
    }
    reports
}

/// Pressing `key` and letting it go with `held` down around it, as
/// `xdotool key` does. A chord commits no text.
fn chord(held: &[&str], key: &str) -> Vec<Report> {
    let mut reports: Vec<Report> = held.iter().map(|name| Report::Down((*name).to_owned())).collect();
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
    {
        let mut frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for report in groups.iter().flatten() {
            let kind = match report {
                Report::Text(text) => WindowEventKind::Text(WindowTextEvent::Committed(text.clone())),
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
    }
    host_frame(app);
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
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui_mount::presentation_text(&app.world, document, document.element_handle(&app.world, id).unwrap()).unwrap()
}

fn typed(id: &str, first: &[Vec<Report>], rest: &[Vec<Report>]) -> (App, SessionThread, acacia_core::Entity) {
    let (mut app, thread, entity) = fixture();
    if id.starts_with("new-project-") {
        menus::open(&mut app, entity, "menu-file");
        let point = menus::point(&app, entity, "menu-file", Some("new-project"));
        click_at(&mut app, point);
    }
    let point = menus::point(&app, entity, id, None);
    click_at(&mut app, point);
    frame(&mut app, first);
    frame(&mut app, rest);
    run_until_idle(&mut app);
    (app, thread, entity)
}

#[test]
fn select_all_typed_between_letters_in_one_frame_takes_in_the_letters_before_it() {
    let rest = [typing("bc"), chord(&[PRIMARY_MODIFIER], "KeyA"), typing("x")];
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

/// Escape in a focused New Project field dismisses the managed dialog once
/// rather than cancelling the field edit underneath it.
#[test]
fn escape_in_a_new_project_field_closes_the_dialog() {
    for id in ["new-project-name", "new-project-location"] {
        let (mut app, thread, entity) = typed(id, &[typing("a")], &[typing("bc")]);
        let before = text(&app, entity, id);
        assert!(before.contains("abc"), "{id}: {before}");
        let field = {
            let store = app.world.resource::<UIDocumentStore>();
            let document = store.get(entity).unwrap();
            document
                .resolve(&app.world, document.element_handle(&app.world, id).unwrap())
                .ok()
        };
        assert_eq!(menu_keys::focused(&app, entity), field, "{id}");
        frame(&mut app, &[tap("Escape")]);
        app.world.resource_mut::<WindowInputFrames>().begin_frame();
        run_until_idle(&mut app);
        assert!(
            !app.world
                .resource::<acacia_editor_ui::platform::EditorPlatform>()
                .new_project
                .open,
            "{id}: Escape closes the New Project dialog"
        );
        {
            let store = app.world.resource::<UIDocumentStore>();
            let document = store.get(entity).unwrap();
            let dialog = document
                .resolve(
                    &app.world,
                    document.element_handle(&app.world, "new-project-dialog").unwrap(),
                )
                .unwrap();
            let views = acacia_ui_mount::UIWorldViews::new(&app.world);
            assert!(
                !views.tree(document).is_open_popup(dialog),
                "{id}: dialog popup is closed"
            );
        }
        assert_eq!(menu_keys::focused(&app, entity), None, "{id}");
        app.shutdown().unwrap();
        thread.stop().unwrap();
    }
}
