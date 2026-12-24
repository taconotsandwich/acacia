//! The Console of a Play with several games: the name on each line, and the
//! field that shows the entries of one game.

use super::*;
use acacia_core::Entity;
use acacia_editor::presentation::activity::LogGame;
use acacia_ui_api::UICollectionFieldId;
use acacia_ui_mount::{UIBindingValue, UICollectionRecord, UISelectionKey};

const FIELD: &str = "log-game";

/// An entry the game `name` wrote.
fn of_game(name: &str, entry: ConsoleEntry) -> ConsoleEntry {
    ConsoleEntry {
        instance: Some(name.to_owned()),
        ..entry
    }
}

fn info(text: &str) -> ConsoleEntry {
    ConsoleEntry::info(text, "test")
}

/// Fill the empty Console with `entries` and show it.
fn write(app: &mut App, thread: &SessionThread, entries: Vec<ConsoleEntry>) {
    thread
        .handle()
        .with_session(|session| {
            session.clear_console();
            for entry in entries {
                session.push_console_entry(entry);
            }
        })
        .unwrap();
    show(app, "log");
    run_until_idle(app);
}

fn field<'a>(row: &'a UICollectionRecord, name: &str) -> &'a str {
    row.field(UICollectionFieldId::from_name(name))
        .and_then(UIBindingValue::as_text)
        .unwrap()
}

/// The lines of the Console, as the name each shows and its text.
fn lines(app: &App, canvas: Entity) -> Vec<(String, String)> {
    let logs = source(app, canvas, "logs").node;
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    rows(app, canvas, "logs")
        .iter()
        .map(|row| {
            let label = document
                .collection_item_handle(&app.world, logs, &row.key, "log-row-game")
                .unwrap();
            let hidden = acacia_ui_mount::presentation_hidden(&app.world, document, label).unwrap();
            let name = acacia_ui_mount::presentation_text(&app.world, document, label).unwrap();
            assert_eq!(hidden, name.is_empty(), "a line without a name keeps no room for one");
            (name, field(row, "summary").to_owned())
        })
        .collect()
}

fn line(game: &str, text: &str) -> (String, String) {
    (game.to_owned(), text.to_owned())
}

/// The options of the field, by their labels.
fn options(app: &App, canvas: Entity) -> Vec<String> {
    let options = rows(app, canvas, "log-game-options");
    options.iter().map(|row| field(row, "label").to_owned()).collect()
}

fn hidden(app: &App, canvas: Entity, id: &str) -> bool {
    let element = source(app, canvas, id).node;
    let store = app.world.resource::<UIDocumentStore>();
    acacia_ui_mount::presentation_hidden(&app.world, store.get(canvas).unwrap(), element).unwrap()
}

/// The key of the option the field shows.
fn shown(app: &App, canvas: Entity) -> Option<UISelectionKey> {
    let element = source(app, canvas, FIELD).node;
    let store = app.world.resource::<UIDocumentStore>();
    acacia_ui_mount::presentation_selected_key(&app.world, store.get(canvas).unwrap(), element).unwrap()
}

fn key(name: &str) -> Option<UISelectionKey> {
    Some(UISelectionKey::Text(name.into()))
}

fn is_open(app: &App, canvas: Entity) -> bool {
    let element = source(app, canvas, FIELD).node;
    let store = app.world.resource::<UIDocumentStore>();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    acacia_ui_mount::systems::controls::select::is_open(views.tree(store.get(canvas).unwrap()), element)
}

/// Choose the option `key` of the field with the pointer.
fn choose(app: &mut App, canvas: Entity, key: &str) {
    click_at(app, menus::point(app, canvas, FIELD, None));
    assert!(is_open(app, canvas));
    let option = {
        let list = source(app, canvas, FIELD).node;
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(canvas)
            .unwrap()
            .collection_item_handle(&app.world, list, &UISelectionKey::Text(key.into()), "log-game-option")
            .unwrap()
    };
    let point = hierarchy::center(app, canvas, option);
    click_at(app, point);
    assert!(!is_open(app, canvas));
}

fn chosen(thread: &SessionThread) -> LogGame {
    let games = thread.handle().read().snapshot.log_panel.games.clone();
    games.expect("the Console tells games apart").shown
}

fn stop(mut app: App, thread: SessionThread) {
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn the_console_of_one_game_shows_no_name_and_no_field() {
    let (mut app, thread, canvas) = fixture();

    write(
        &mut app,
        &thread,
        vec![info("Opened"), of_game("client", info("Joined"))],
    );

    assert_eq!(lines(&app, canvas), [line("", "Opened"), line("", "Joined")]);
    assert!(hidden(&app, canvas, "log-games"));
    assert!(hidden(&app, canvas, "log-detail-game"));
    stop(app, thread);
}

#[test]
fn the_console_of_several_games_names_the_game_of_each_line() {
    let (mut app, thread, canvas) = fixture();

    write(
        &mut app,
        &thread,
        vec![
            info("Opened"),
            of_game("server", info("Listening")),
            of_game("client", info("Joined")),
        ],
    );

    assert_eq!(
        lines(&app, canvas),
        [
            line("", "Opened"),
            line("server", "Listening"),
            line("client", "Joined"),
        ]
    );
    assert!(!hidden(&app, canvas, "log-games"));
    assert_eq!(options(&app, canvas), ["All games", "Editor", "server", "client"]);
    assert_eq!(shown(&app, canvas), key("all"));
    let field = source(&app, canvas, FIELD).node;
    assert_eq!(
        tooltips::hint(&mut app, canvas, field).as_deref(),
        Some("Show the entries of one game")
    );

    let detail = |app: &App| {
        let label = source(app, canvas, "log-detail-game").node;
        let store = app.world.resource::<UIDocumentStore>();
        let text = acacia_ui_mount::presentation_text(&app.world, store.get(canvas).unwrap(), label).unwrap();
        (!hidden(app, canvas, "log-detail-game")).then_some(text)
    };
    assert_eq!(detail(&app).as_deref(), Some("client"), "the newest line is selected");
    let first = {
        let logs = source(&app, canvas, "logs").node;
        let first = &rows(&app, canvas, "logs")[0].key;
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(canvas).unwrap();
        document
            .collection_item_handle(&app.world, logs, first, "log-row")
            .unwrap()
    };
    let point = hierarchy::center(&app, canvas, first);
    click_at(&mut app, point);
    assert_eq!(detail(&app), None, "the editor itself has no name");
    stop(app, thread);
}

#[test]
fn the_field_shows_the_entries_of_the_editor_or_of_one_game() {
    let (mut app, thread, canvas) = fixture();
    // A game may have the name of any option.
    write(
        &mut app,
        &thread,
        vec![
            info("Opened"),
            of_game("editor", info("Listening")),
            of_game("all", info("Joined")),
        ],
    );

    choose(&mut app, canvas, "editor");
    assert_eq!(chosen(&thread), LogGame::Editor);
    assert_eq!(lines(&app, canvas), [line("", "Opened")]);
    assert_eq!(shown(&app, canvas), key("editor"));

    choose(&mut app, canvas, "game:editor");
    assert_eq!(chosen(&thread), LogGame::Named("editor".into()));
    assert_eq!(lines(&app, canvas), [line("editor", "Listening")]);
    assert_eq!(shown(&app, canvas), key("game:editor"));

    choose(&mut app, canvas, "game:all");
    assert_eq!(lines(&app, canvas), [line("all", "Joined")]);

    choose(&mut app, canvas, "all");
    assert_eq!(chosen(&thread), LogGame::All);
    assert_eq!(lines(&app, canvas).len(), 3);
    stop(app, thread);
}

#[test]
fn the_field_is_used_with_the_keyboard() {
    let (mut app, thread, canvas) = fixture();
    write(
        &mut app,
        &thread,
        vec![of_game("server", info("Listening")), of_game("client", info("Joined"))],
    );
    let field = source(&app, canvas, FIELD).node;

    viewport::keys(&mut app, &[("ShiftLeft", true)]);
    viewport::keys(&mut app, &[("Tab", true)]);
    viewport::keys(&mut app, &[("Tab", false), ("ShiftLeft", false)]);
    assert_eq!(
        press_focus::focused(&app),
        Some(field),
        "the field comes before the command field"
    );

    menu_keys::key(&mut app, "Enter");
    assert!(is_open(&app, canvas));
    menu_keys::key(&mut app, "ArrowDown");
    menu_keys::key(&mut app, "ArrowDown");
    menu_keys::key(&mut app, "Enter");

    assert!(!is_open(&app, canvas));
    assert_eq!(chosen(&thread), LogGame::Named("server".into()));
    assert_eq!(lines(&app, canvas), [line("server", "Listening")]);
    stop(app, thread);
}

#[test]
fn the_shown_game_works_together_with_the_levels_and_with_collapse() {
    let (mut app, thread, canvas) = fixture();
    write(
        &mut app,
        &thread,
        vec![
            of_game("server", info("Tick")),
            of_game("client", info("Tick")),
            of_game("server", info("Tick")),
            of_game("server", ConsoleEntry::error("Lost", "test")),
        ],
    );
    choose(&mut app, canvas, "game:server");
    assert_eq!(lines(&app, canvas).len(), 3);

    let toggle = |app: &mut App, id: &str| click_at(app, menus::point(app, canvas, id, None));
    toggle(&mut app, "log-collapse");
    assert_eq!(
        lines(&app, canvas),
        [line("server", "Tick"), line("server", "Lost")],
        "the same line of the other game does not count"
    );
    toggle(&mut app, "log-error");
    assert_eq!(lines(&app, canvas), [line("server", "Tick")]);

    choose(&mut app, canvas, "all");
    assert_eq!(lines(&app, canvas), [line("server", "Tick"), line("client", "Tick")]);
    stop(app, thread);
}

const DUEL_AND_SOLO: &str = "[[plans.duel.instance]]\nname = \"red\"\n\
                             [[plans.duel.instance]]\nname = \"blue\"\n\
                             [[plans.solo.instance]]\nname = \"one\"\n";

#[test]
fn the_field_follows_the_games_of_play() {
    let (_temp, mut app, thread, canvas) = transport::project_with(transport::Backend::default(), DUEL_AND_SOLO);
    let play = |app: &mut App, plan: &'static str| {
        thread
            .handle()
            .with_session(|session| {
                session.exit_play_mode().unwrap();
                session.choose_play_plan(plan, Default::default()).unwrap();
                session.enter_play_mode().unwrap();
                session.clear_console();
            })
            .unwrap();
        run_until_idle(app);
    };
    let say = |app: &mut App, game: &str| {
        let entry = of_game(game, info("Ready"));
        thread
            .handle()
            .with_session(|session| session.push_console_entry(entry))
            .unwrap();
        run_until_idle(app);
    };
    show(&mut app, "log");

    play(&mut app, "duel");
    assert!(!hidden(&app, canvas, "log-games"), "Play has two games");
    assert_eq!(options(&app, canvas), ["All games", "Editor"]);
    say(&mut app, "red");
    say(&mut app, "blue");
    choose(&mut app, canvas, "game:blue");
    assert_eq!(lines(&app, canvas), [line("blue", "Ready")]);

    play(&mut app, "duel");
    say(&mut app, "red");
    assert_eq!(options(&app, canvas), ["All games", "Editor", "red", "blue"]);
    assert_eq!(
        shown(&app, canvas),
        key("game:blue"),
        "the choice outlives the second Play"
    );
    assert!(lines(&app, canvas).is_empty());

    play(&mut app, "solo");
    say(&mut app, "one");
    assert!(hidden(&app, canvas, "log-games"));
    assert_eq!(lines(&app, canvas), [line("", "Ready")]);

    play(&mut app, "duel");
    say(&mut app, "red");
    assert_eq!(
        shown(&app, canvas),
        key("all"),
        "a Play without the game ended the choice"
    );
    assert_eq!(lines(&app, canvas), [line("red", "Ready")]);
    stop(app, thread);
}
