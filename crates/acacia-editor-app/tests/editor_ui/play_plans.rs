//! The menu of Play's plans beside the Play button, and the status text of a
//! Play whose games wait for one another.

use super::*;
use acacia_core::Entity;
use acacia_editor::play::{PlayLaunchValue, PlaySessionState};
use acacia_ui_api::UICollectionFieldId;
use acacia_ui_mount::{UIBindingValue, UISelectionKey};
use acacia_window::WindowMenus;
use transport::{Backend, enter, play_state, press, project, project_with, state, try_enter};

const PLAN: &str = "world-transport-plan";
const GAME_PLAN: &str = "game-transport-plan";
const POPUP: &str = "play-plan-popup";

const DUEL_AND_SOLO: &str = "[[plans.duel.instance]]\nname = \"red\"\n\
                             [[plans.duel.instance]]\nname = \"blue\"\n\
                             [[plans.solo.instance]]\nname = \"one\"\n";

fn named(app: &App, entity: Entity, id: &str) -> Entity {
    let store = app.world.resource::<UIDocumentStore>();
    store.get(entity).unwrap().element_handle(&app.world, id).unwrap()
}

fn text(app: &App, entity: Entity, id: &str) -> String {
    let element = named(app, entity, id);
    let store = app.world.resource::<UIDocumentStore>();
    acacia_ui_mount::presentation_text(&app.world, store.get(entity).unwrap(), element).unwrap()
}

/// The plan the button `pill` names.
fn shown_plan(app: &App, entity: Entity, pill: &str) -> String {
    text(app, entity, &format!("{pill}-name"))
}

/// The row of `plan` in the menu.
fn option(app: &App, entity: Entity, plan: &str) -> Entity {
    let list = named(app, entity, "play-plan-options");
    let store = app.world.resource::<UIDocumentStore>();
    let key = UISelectionKey::Text(plan.into());
    store
        .get(entity)
        .unwrap()
        .collection_item_handle(&app.world, list, &key, "play-plan-option")
        .unwrap()
}

fn click_option(app: &mut App, entity: Entity, plan: &str) {
    let point = hierarchy::center(app, entity, option(app, entity, plan));
    click_at(app, point);
}

/// The plans of the menu, as the name, the source and whether it is marked.
fn listed(app: &App, entity: Entity) -> Vec<(String, String, bool)> {
    let of = |row: &acacia_ui_mount::UICollectionRecord, name: &str| {
        let field = row.field(UICollectionFieldId::from_name(name));
        field.and_then(UIBindingValue::as_text).unwrap().to_owned()
    };
    activity::rows(app, entity, "play-plans")
        .iter()
        .map(|row| {
            let chosen = row.field(UICollectionFieldId::from_name("chosen"));
            assert_eq!(
                of(row, "state") == "current",
                chosen == Some(&UIBindingValue::boolean(true)),
                "the row of the marked plan is drawn as the current one"
            );
            (of(row, "label"), of(row, "source"), of(row, "state") == "current")
        })
        .collect()
}

fn row(name: &str, source: &str, chosen: bool) -> (String, String, bool) {
    (name.to_owned(), source.to_owned(), chosen)
}

fn chosen(thread: &SessionThread) -> String {
    thread.handle().read().snapshot.play_plans.chosen.clone()
}

fn is_open(app: &App, entity: Entity) -> bool {
    menu_keys::is_open(app, entity, POPUP)
}

/// The menu hangs from the button `pill`, moved left where the window ends.
fn assert_under(app: &App, entity: Entity, pill: &str) {
    let under = asset_browser::rect(app, entity, pill, None);
    let popup = asset_browser::rect(app, entity, POPUP, None);
    assert_eq!(popup.y, under.y + under.height.get() + 4.0, "{under:?} {popup:?}");
    assert!(
        popup.x <= under.x && under.x + under.width.get() <= popup.x + popup.width.get(),
        "{under:?} {popup:?}"
    );
}

fn play_menu(app: &App) -> Option<acacia_window::WindowMenuItem> {
    menu_items::item(app, "play-plan")
}

fn last_notification(app: &App, entity: Entity) -> String {
    let rows = activity::rows(app, entity, "notifications");
    let message = rows[0].field(UICollectionFieldId::from_name("message"));
    message.and_then(UIBindingValue::as_text).unwrap().to_owned()
}

fn stop(app: App, thread: SessionThread) {
    let mut app = app;
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_project_with_one_plan_shows_no_plan_menu() {
    let (_temp, app, thread, entity) = project(Backend::default());

    assert!(!state(&app, entity, PLAN).0);
    assert!(play_menu(&app).is_none());
    assert_eq!(listed(&app, entity), [row("Client", "Editor", true)]);
    stop(app, thread);
}

#[test]
fn the_plan_menu_lists_every_plan_and_marks_the_chosen_one() {
    let (_temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    assert_eq!(state(&app, entity, PLAN), (true, true, false));
    assert_eq!(shown_plan(&app, entity, PLAN), "Client");
    let button = named(&app, entity, PLAN);
    assert_eq!(
        tooltips::hint(&mut app, entity, button).as_deref(),
        Some("Choose the play plan")
    );

    press(&mut app, entity, PLAN);

    assert!(is_open(&app, entity));
    assert_eq!(tooltips::shown(&app, entity), None, "the hint leaves the menu free");
    assert_eq!(
        listed(&app, entity),
        [
            row("Client", "Editor", true),
            row("duel", "test-project.acaprj", false),
            row("solo", "test-project.acaprj", false),
        ]
    );
    assert_under(&app, entity, PLAN);
    for count in ["servers", "clients", "bots"] {
        assert!(!state(&app, entity, &format!("play-plan-{count}-row")).0, "{count}");
    }
    assert!(!state(&app, entity, "play-plan-problem").0);

    click_option(&mut app, entity, "duel");

    assert!(!is_open(&app, entity), "a plan without numbers closes the menu");
    assert_eq!(chosen(&thread), "duel");
    assert_eq!(shown_plan(&app, entity, PLAN), "duel");
    assert_eq!(
        listed(&app, entity),
        [
            row("Client", "Editor", false),
            row("duel", "test-project.acaprj", true),
            row("solo", "test-project.acaprj", false),
        ]
    );
    stop(app, thread);
}

#[test]
fn the_plan_menu_closes_without_a_choice_and_gives_the_keyboard_back() {
    let (_temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    let filter = press_focus::focus_the_filter(&mut app, entity);

    press(&mut app, entity, PLAN);
    assert!(is_open(&app, entity));
    assert_eq!(press_focus::focused(&app), Some(option(&app, entity, "Client")));
    press(&mut app, entity, PLAN);
    assert!(!is_open(&app, entity), "a second press closes it");
    assert_eq!(press_focus::focused(&app), Some(filter));

    press(&mut app, entity, PLAN);
    menu_keys::key(&mut app, "Escape");
    assert!(!is_open(&app, entity));
    assert_eq!(press_focus::focused(&app), Some(filter));

    press(&mut app, entity, PLAN);
    assert!(is_open(&app, entity), "a menu that was dismissed opens again");
    let status = menus::point(&app, entity, "status", None);
    click_at(&mut app, status);
    assert!(!is_open(&app, entity));
    assert_ne!(
        press_focus::focused(&app),
        Some(filter),
        "the press that closed it says where the keyboard goes"
    );
    assert_eq!(chosen(&thread), "Client");
    let button = named(&app, entity, PLAN);
    assert!(tooltips::hint(&mut app, entity, button).is_some());
    stop(app, thread);
}

#[test]
fn a_plan_is_chosen_with_the_keyboard_through_the_play_menu() {
    let (_temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    assert!(play_menu(&app).unwrap().enabled);
    let filter = press_focus::focus_the_filter(&mut app, entity);

    menus::open(&mut app, entity, "menu-play");
    menu_keys::key(&mut app, "ArrowUp");
    assert!(menu_keys::current(&app, entity, "menu-play", "play-plan"));
    menu_keys::key(&mut app, "Enter");
    assert!(is_open(&app, entity));
    assert_eq!(press_focus::focused(&app), Some(option(&app, entity, "Client")));

    menu_keys::key(&mut app, "Tab");
    menu_keys::key(&mut app, "Tab");
    menu_keys::key(&mut app, "Enter");

    assert_eq!(chosen(&thread), "solo");
    assert!(!is_open(&app, entity));
    assert_eq!(press_focus::focused(&app), Some(filter));
    press(&mut app, entity, PLAN);
    assert_eq!(
        press_focus::focused(&app),
        Some(option(&app, entity, "solo")),
        "the keyboard starts at the chosen plan"
    );
    stop(app, thread);
}

#[test]
fn the_plan_menu_opens_under_the_pressed_pill() {
    let (_temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    activity::show(&mut app, "game-view");

    press(&mut app, entity, GAME_PLAN);
    assert!(is_open(&app, entity));
    assert_under(&app, entity, GAME_PLAN);
    press(&mut app, entity, GAME_PLAN);
    assert!(!is_open(&app, entity));

    press(&mut app, entity, GAME_PLAN);
    click_option(&mut app, entity, "solo");
    assert_eq!(chosen(&thread), "solo");
    assert_eq!(
        [PLAN, GAME_PLAN].map(|pill| shown_plan(&app, entity, pill)),
        ["solo", "solo"]
    );
    stop(app, thread);
}

/// Run the command "Play Plan…" as the menus of `window` do.
fn run_play_plan(app: &mut App, window: acacia_window::WindowId) {
    let mut menus = app.world.resource_mut::<WindowMenus>();
    assert!(menus.activate(window, "play-plan", false));
    run_until_idle(app);
}

#[test]
fn the_play_plan_command_opens_the_menu_under_a_pill_the_window_shows() {
    let (_temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    activity::show(&mut app, "game-view");
    run_play_plan(&mut app, PRIMARY_WINDOW_ID);
    assert!(is_open(&app, entity));
    assert_under(&app, entity, PLAN);
    stop(app, thread);

    let (_temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    let window = menus::float(&mut app, entity, "game-view");
    run_play_plan(&mut app, window);
    assert!(is_open(&app, entity));
    assert_under(&app, entity, GAME_PLAN);
    stop(app, thread);

    let (_temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    let window = menus::float(&mut app, entity, "inspector");
    run_play_plan(&mut app, window);
    assert!(!is_open(&app, entity));
    let refusal = last_notification(&app, entity);
    assert!(refusal.contains("which this window does not show"), "{refusal}");
    stop(app, thread);
}

#[test]
fn no_plan_is_chosen_while_play_runs_and_the_button_says_why() {
    let (_temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    press(&mut app, entity, PLAN);
    click_option(&mut app, entity, "solo");
    press_focus::focus_the_filter(&mut app, entity);
    press(&mut app, entity, PLAN);
    assert!(is_open(&app, entity));

    thread
        .handle()
        .with_session(|session| session.enter_play_mode().map(|_| ()))
        .unwrap()
        .unwrap();
    activity::show(&mut app, "game-view");

    assert_eq!(play_state(&thread), PlaySessionState::Playing);
    assert!(!is_open(&app, entity), "Play closes the menu");
    assert_eq!(
        press_focus::focused(&app),
        Some(named(&app, entity, "game-input")),
        "the game has the keyboard"
    );
    assert_eq!(state(&app, entity, GAME_PLAN), (true, false, false));
    assert_eq!(shown_plan(&app, entity, GAME_PLAN), "solo");
    press(&mut app, entity, GAME_PLAN);
    assert!(!is_open(&app, entity));
    assert!(!play_menu(&app).unwrap().enabled);
    let button = named(&app, entity, GAME_PLAN);
    assert_eq!(
        tooltips::hint(&mut app, entity, button).as_deref(),
        Some("Stop play mode to choose another plan")
    );

    press(&mut app, entity, "game-transport-stop");
    assert_eq!(state(&app, entity, GAME_PLAN), (true, true, false));
    assert!(!is_open(&app, entity), "the menu stays closed after Play");
    stop(app, thread);
}

#[test]
fn a_manifest_that_cannot_be_read_shows_its_reason_beside_the_client() {
    let (temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    press(&mut app, entity, PLAN);
    click_option(&mut app, entity, "duel");

    transport::write_manifest(temp.path(), "[[plans.broken.instance]]\nname = \"Not Kebab\"\n");
    let reason = thread
        .handle()
        .with_session(|session| {
            assert!(session.reread_play_plans());
            session.play_plans().unwrap_err().to_string()
        })
        .unwrap();
    run_until_idle(&mut app);

    assert_eq!(shown_plan(&app, entity, PLAN), "duel", "Play would start this one");
    press(&mut app, entity, PLAN);
    assert!(state(&app, entity, "play-plan-problem").0);
    assert_eq!(text(&app, entity, "play-plan-problem"), reason);
    assert_eq!(listed(&app, entity), [row("Client", "Editor", false)]);
    assert_eq!(press_focus::focused(&app), Some(option(&app, entity, "Client")));

    click_option(&mut app, entity, "Client");
    assert_eq!(chosen(&thread), "Client");
    assert!(state(&app, entity, PLAN).0, "the reason stays in reach");
    let refusal = try_enter(&mut app, &thread, entity).unwrap_err();
    assert!(refusal.contains("invalid play plan 'broken'"), "{refusal}");
    stop(app, thread);
}

#[test]
fn a_plan_that_is_gone_when_it_is_chosen_is_refused_in_words() {
    let (temp, mut app, thread, entity) = project_with(Backend::default(), DUEL_AND_SOLO);
    press(&mut app, entity, PLAN);
    transport::write_manifest(temp.path(), "");

    click_option(&mut app, entity, "duel");

    assert_eq!(chosen(&thread), "Client");
    let refusal = last_notification(&app, entity);
    assert!(refusal.contains("Play has no plan 'duel'"), "{refusal}");
    stop(app, thread);
}

/// A client and a spectator that both wait for the server, which steps first
/// and so publishes what a step publishes.
const LOBBY: &str = "[[plans.lobby.instance]]\nname = \"server\"\n\
                     [[plans.lobby.instance]]\nname = \"client\"\n\
                     launch = { \"net.connect\" = \"{server:net.address}\" }\n\
                     [[plans.lobby.instance]]\nname = \"spectator\"\n\
                     launch = { \"net.watch\" = \"{server:net.lobby}\" }\n";

#[test]
fn the_status_names_the_games_that_wait_while_some_do() {
    let backend = Backend::default();
    let publishes = backend.publishes.clone();
    let (_temp, mut app, thread, entity) = project_with(backend, LOBBY);
    let step = |app: &mut App, key: &str| {
        publishes.lock().unwrap().push(PlayLaunchValue::new(key, "here"));
        thread
            .handle()
            .with_session(|session| session.step_play_mode(1).map(|_| ()))
            .unwrap()
            .unwrap();
        run_until_idle(app);
    };
    press(&mut app, entity, PLAN);
    click_option(&mut app, entity, "lobby");
    assert_eq!(text(&app, entity, "status-play"), "");

    enter(&mut app, &thread, entity);
    run_until_idle(&mut app);
    assert_eq!(
        text(&app, entity, "status-play"),
        "Playing | 2 games wait: client, spectator"
    );

    step(&mut app, "net.address");
    assert_eq!(text(&app, entity, "status-play"), "Playing | 1 game waits: spectator");

    step(&mut app, "net.lobby");
    assert_eq!(text(&app, entity, "status-play"), "Playing");

    press(&mut app, entity, "world-transport-stop");
    assert_eq!(text(&app, entity, "status-play"), "");
    stop(app, thread);
}
