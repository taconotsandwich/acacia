//! The running games of Play in the shell: the Game View's tabs, the picker
//! of the Hierarchy, the Inspector's header and the shortcuts, and where the
//! keyboard and the selection go as another game is shown.

use std::sync::atomic::Ordering;

use super::*;
use acacia_core::Entity;
use acacia_editor::play::{PlayComposition, PlayInput, PlayLaunchValue, PlayTextInput, PlayWorldView};
use acacia_editor::session::EditorSession;
use acacia_ui_api::UICollectionFieldId;
use acacia_ui_mount::{UIBindingValue, UICollectionRecord, UISelectionKey};
use acacia_window::{
    WindowCommand, WindowEvent, WindowEventKind, WindowInputFrames, WindowMenuItem, WindowMenus, WindowShortcut,
    WindowTextEvent,
};
use transport::{Backend, Stage, project_with, state};

/// One game; two; two with a server between them, which has no window; and one
/// that waits for the other.
const PLANS: &str = "[[plans.solo.instance]]\nname = \"one\"\n\
                     [[plans.duel.instance]]\nname = \"red\"\n\
                     [[plans.duel.instance]]\nname = \"blue\"\n\
                     [[plans.trio.instance]]\nname = \"red\"\n\
                     [[plans.trio.instance]]\nname = \"server\"\nrole = \"server\"\n\
                     [[plans.trio.instance]]\nname = \"blue\"\n\
                     [[plans.lobby.instance]]\nname = \"red\"\n\
                     [[plans.lobby.instance]]\nname = \"blue\"\n\
                     launch = { \"net.connect\" = \"{red:net.address}\" }\n";

const NO_PICTURE: &str = "This game has no picture.";

/// The editor with the Game View shown and a plan chosen.
struct Games {
    _temp: tempfile::TempDir,
    app: App,
    thread: SessionThread,
    entity: Entity,
    backend: Backend,
}

impl Games {
    fn ready(plan: &'static str) -> Self {
        let backend = Backend::default();
        let (temp, mut app, thread, entity) = project_with(backend.clone(), PLANS);
        activity::show(&mut app, "game-view");
        let mut games = Self {
            _temp: temp,
            app,
            thread,
            entity,
            backend,
        };
        games.session(move |session| {
            session.choose_play_plan(plan, Default::default()).unwrap();
        });
        games
    }

    /// Play with `plan` running.
    fn play(plan: &'static str) -> Self {
        let mut games = Self::ready(plan);
        games.enter();
        games
    }

    fn enter(&mut self) {
        self.session(|session| {
            session.enter_play_mode().unwrap();
        });
    }

    fn stop(&mut self) {
        self.session(|session| {
            session.exit_play_mode().unwrap();
        });
    }

    fn step(&mut self) {
        self.session(|session| {
            session.step_play_mode(1).unwrap();
        });
    }

    /// Run `change` on the session, then let the shell catch up.
    fn session<T: Send + 'static>(&mut self, change: impl FnOnce(&mut EditorSession) -> T + Send + 'static) -> T {
        let value = self.thread.handle().with_session(change).unwrap();
        run_until_idle(&mut self.app);
        value
    }

    /// What the test knows of the running game `name`. The games of these
    /// plans start in the order of their plan.
    fn game(&self, name: &str) -> Stage {
        let snapshot = self.thread.handle().read().snapshot;
        let index = snapshot.play_instances.iter().position(|game| game.name == name);
        self.backend.started.lock().unwrap()[index.unwrap()].clone()
    }

    /// Have the game `name` end in the next step, and step.
    fn end(&mut self, name: &str) {
        self.game(name).ends.store(true, Ordering::SeqCst);
        let ended = self.session(|session| session.step_play_mode(1).unwrap_err().to_string());
        assert!(ended.contains("the game ended"), "{ended}");
    }

    /// The input the game `name` was sent since the last call.
    fn heard(&self, name: &str) -> Vec<PlayInput> {
        std::mem::take(&mut *self.game(name).inputs.lock().unwrap())
    }

    /// The name of the game the panels show.
    fn focus(&self) -> String {
        let snapshot = self.thread.handle().read().snapshot;
        snapshot.play_instances[snapshot.play_focus.unwrap()].name.clone()
    }

    fn named(&self, id: &str) -> Entity {
        activity::source(&self.app, self.entity, id).node
    }

    fn shown(&self, id: &str) -> bool {
        state(&self.app, self.entity, id).0
    }

    fn text(&self, id: &str) -> String {
        let element = self.named(id);
        let store = self.app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_text(&self.app.world, store.get(self.entity).unwrap(), element).unwrap()
    }

    fn rect(&self, id: &str) -> [f32; 4] {
        let rect = asset_browser::rect(&self.app, self.entity, id, None);
        [rect.x, rect.y, rect.width.get(), rect.height.get()]
    }

    /// The element `local` of the item `key` of the collection view `list`.
    fn item(&self, list: &str, key: &str, local: &str) -> Entity {
        let list = self.named(list);
        let store = self.app.world.resource::<UIDocumentStore>();
        store
            .get(self.entity)
            .unwrap()
            .collection_item_handle(&self.app.world, list, &UISelectionKey::Text(key.into()), local)
            .unwrap()
    }

    fn click_on(&mut self, element: Entity) {
        let point = hierarchy::center(&self.app, self.entity, element);
        click_at(&mut self.app, point);
    }

    /// The tabs of the Game View, as the name of each, what it says of a game
    /// that cannot be shown, and whether it is the shown game's. Only the tab
    /// of a game that can be shown takes a press.
    fn tabs(&self) -> Vec<(String, String, bool)> {
        let rows = activity::rows(&self.app, self.entity, "game-tabs");
        assert_eq!(self.shown("game-tabs"), !rows.is_empty());
        rows.iter()
            .map(|row| {
                let name = field(row, "name").to_owned();
                let absence = field(row, "state").to_owned();
                let enabled = {
                    let tab = self.item("game-tabs", &name, "game-tab");
                    let store = self.app.world.resource::<UIDocumentStore>();
                    let document = store.get(self.entity).unwrap();
                    acacia_ui_mount::presentation_enabled(&self.app.world, document, tab).unwrap()
                };
                assert_eq!(enabled, absence.is_empty(), "{name}");
                (name, absence, field(row, "class") == "current")
            })
            .collect()
    }

    fn click_tab(&mut self, game: &str) {
        self.click_on(self.item("game-tabs", game, "game-tab"));
    }

    /// The games the picker of the Hierarchy offers.
    fn offered(&self) -> Vec<String> {
        let options = activity::rows(&self.app, self.entity, "hierarchy-game-options");
        options.iter().map(|row| field(row, "label").to_owned()).collect()
    }

    /// The game the picker of the Hierarchy shows.
    fn picked(&self) -> Option<UISelectionKey> {
        let picker = self.named("hierarchy-game");
        let store = self.app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_selected_key(&self.app.world, store.get(self.entity).unwrap(), picker).unwrap()
    }

    fn pick(&mut self, game: &str) {
        self.click_on(self.named("hierarchy-game"));
        self.click_on(self.item("hierarchy-game", game, "hierarchy-game-option"));
    }

    fn keys(&mut self, edges: &[(&str, bool)]) {
        viewport::keys(&mut self.app, edges);
    }

    /// Press the shortcut of the menu command `command`: the primary modifier
    /// with `key`. A native menu bar runs the command on macOS.
    fn shortcut(&mut self, key: &str, command: &str) {
        self.keys(&[(PRIMARY_MODIFIER, true)]);
        if cfg!(target_os = "macos") {
            let mut menus = self.app.world.resource_mut::<WindowMenus>();
            assert!(menus.activate(PRIMARY_WINDOW_ID, command, false));
        }
        self.keys(&[(key, true)]);
        self.keys(&[(key, false), (PRIMARY_MODIFIER, false)]);
    }

    fn next(&mut self) {
        self.shortcut("PageDown", "next-game");
    }

    fn previous(&mut self) {
        self.shortcut("PageUp", "previous-game");
    }

    fn menu_item(&self, id: &str) -> Option<WindowMenuItem> {
        menu_items::item(&self.app, id)
    }

    fn focus_the_filter(&mut self) -> Entity {
        press_focus::focus_the_filter(&mut self.app, self.entity)
    }

    #[track_caller]
    fn assert_keyboard(&self, element: Entity, why: &str) {
        assert_eq!(press_focus::focused(&self.app), Some(element), "{why}");
    }

    fn finish(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }
}

fn field<'a>(row: &'a UICollectionRecord, name: &str) -> &'a str {
    row.field(UICollectionFieldId::from_name(name))
        .and_then(UIBindingValue::as_text)
        .unwrap()
}

fn tab(name: &str, absence: &str, current: bool) -> (String, String, bool) {
    (name.to_owned(), absence.to_owned(), current)
}

fn key(name: &str) -> Option<UISelectionKey> {
    Some(UISelectionKey::Text(name.into()))
}

/// Whether `inputs` press or hold `key`.
fn holds(inputs: &[PlayInput], key: &str) -> bool {
    inputs
        .iter()
        .any(|input| matches!(input, PlayInput::Keys(keys) if keys.iter().any(|held| held == key)))
}

#[test]
fn one_game_shows_no_tabs_and_the_panels_name_no_game() {
    let mut games = Games::ready("solo");
    let stage = games.rect("game-stage");

    games.enter();

    assert!(games.tabs().is_empty());
    assert_eq!(games.rect("game-stage"), stage, "the stage keeps its place");
    assert!(!games.shown("inspector-game"));
    assert!(games.shown("hierarchy-games"));
    assert_eq!(games.offered(), ["one (client)"]);
    assert_eq!(games.picked(), key("one"));
    assert!(games.menu_item("next-game").is_none());
    assert!(games.menu_item("previous-game").is_none());

    games.heard("one");
    games.keys(&[(PRIMARY_MODIFIER, true)]);
    games.keys(&[("PageDown", true)]);
    assert!(
        holds(&games.heard("one"), "PageDown"),
        "keys that lead to no other game are the game's"
    );
    games.finish();
}

#[test]
fn a_tab_stands_for_each_game_with_a_window_in_the_order_of_the_plan() {
    let mut games = Games::play("trio");
    assert_eq!(games.tabs(), [tab("red", "", true), tab("blue", "", false)]);
    let [x, y, width, height] = games.rect("game-tabs");
    let [stage_x, stage_y, stage_width, _] = games.rect("game-stage");
    assert_eq!([stage_x, stage_y, stage_width], [x, y + height, width]);

    games.end("blue");

    assert_eq!(games.tabs(), [tab("red", "", true), tab("blue", "Failed", false)]);
    games.click_tab("blue");
    assert_eq!(games.focus(), "red");
    games.finish();
}

#[test]
fn the_tab_of_a_game_that_waits_says_so_until_it_starts() {
    let mut games = Games::play("lobby");
    assert_eq!(games.tabs(), [tab("red", "", true), tab("blue", "Waiting", false)]);
    assert_eq!(games.offered(), ["red (client)"], "only a running game is picked");
    assert!(!games.menu_item("next-game").unwrap().enabled);
    games.click_tab("blue");
    assert_eq!(games.focus(), "red");

    let address = PlayLaunchValue::new("net.address", "here");
    games.backend.publishes.lock().unwrap().push(address);
    games.step();

    assert_eq!(games.tabs(), [tab("red", "", true), tab("blue", "", false)]);
    assert_eq!(games.offered(), ["red (client)", "blue (client)"]);
    assert!(games.menu_item("next-game").unwrap().enabled);
    games.click_tab("blue");
    assert_eq!(games.focus(), "blue");
    games.finish();
}

#[test]
fn a_click_on_a_tab_shows_its_game_and_gives_it_the_keyboard() {
    let mut games = Games::ready("duel");
    let filter = games.focus_the_filter();
    games.enter();
    let frame = games.named("game-input");
    games.assert_keyboard(frame, "Play gives the frame the keyboard");

    games.click_tab("blue");

    assert_eq!(games.focus(), "blue");
    assert_eq!(games.tabs(), [tab("red", "", false), tab("blue", "", true)]);
    assert_eq!(games.picked(), key("blue"));
    games.assert_keyboard(frame, "the shown game keeps it");
    games.heard("red");
    games.keys(&[("KeyW", true)]);
    games.keys(&[("KeyW", false)]);
    assert!(holds(&games.heard("blue"), "KeyW"));
    assert!(!holds(&games.heard("red"), "KeyW"));

    games.focus_the_filter();
    games.click_tab("red");
    games.assert_keyboard(frame, "a tab takes the keyboard from a text field");
    games.focus_the_filter();
    games.click_tab("red");
    games.assert_keyboard(frame, "the tab of the shown game too");

    games.stop();
    games.assert_keyboard(filter, "Stop gives it back to what held it before Play");
    assert!(games.tabs().is_empty());
    games.finish();
}

#[test]
fn the_shortcuts_lead_around_the_games_that_run() {
    let mut games = Games::play("trio");
    for (id, label, press) in [
        ("next-game", "Next Game", "Keyboard/PageDown"),
        ("previous-game", "Previous Game", "Keyboard/PageUp"),
    ] {
        let item = games.menu_item(id).unwrap();
        assert_eq!((item.label.as_str(), item.enabled), (label, true));
        assert_eq!(item.shortcut, Some(WindowShortcut::new(press, true, false)));
    }

    for game in ["server", "blue", "red"] {
        games.next();
        assert_eq!(games.focus(), game);
    }
    for game in ["blue", "server", "red"] {
        games.previous();
        assert_eq!(games.focus(), game);
    }

    games.end("server");
    games.next();
    assert_eq!(games.focus(), "blue", "a game that ended is left out");
    games.end("red");
    assert!(!games.menu_item("next-game").unwrap().enabled);
    assert!(!games.menu_item("previous-game").unwrap().enabled);
    games.finish();
}

#[test]
fn no_game_hears_the_shortcut_that_shows_another() {
    let mut games = Games::play("duel");
    games.heard("red");

    games.next();
    let (red, blue) = (games.heard("red"), games.heard("blue"));
    assert_eq!(games.focus(), "blue");
    assert!(!holds(&red, "PageDown"), "{red:?}");
    assert!(
        red.contains(&PlayInput::Keys(Vec::new())),
        "red lets go of the modifier"
    );
    assert!(!holds(&blue, "PageDown") && !holds(&blue, PRIMARY_MODIFIER), "{blue:?}");

    games.previous();
    let (red, blue) = (games.heard("red"), games.heard("blue"));
    assert_eq!(games.focus(), "red");
    assert!(!holds(&red, "PageUp") && !holds(&red, PRIMARY_MODIFIER), "{red:?}");
    assert!(!holds(&blue, "PageUp"), "{blue:?}");

    games.keys(&[("PageDown", true)]);
    assert!(holds(&games.heard("red"), "PageDown"), "the key alone is the game's");
    games.finish();
}

#[test]
fn a_shortcut_takes_the_keyboard_only_where_the_game_view_shows() {
    let mut games = Games::play("duel");
    let frame = games.named("game-input");
    games.focus_the_filter();
    games.next();
    assert_eq!(games.focus(), "blue");
    games.assert_keyboard(frame, "a text field gives the shortcut to the menu");

    activity::show(&mut games.app, "viewport");
    let filter = games.focus_the_filter();
    games.next();
    assert_eq!(games.focus(), "red");
    games.assert_keyboard(filter, "a hidden frame takes no keyboard");
    activity::show(&mut games.app, "game-view");
    games.assert_keyboard(filter, "nor does it once it shows again");
    games.finish();
}

#[test]
fn the_panels_and_the_keyboard_leave_a_game_that_ends() {
    let mut games = Games::play("duel");
    let frame = games.named("game-input");
    games.keys(&[("KeyW", true)]);
    assert!(holds(&games.heard("red"), "KeyW"));

    games.end("red");

    assert_eq!(games.focus(), "blue");
    assert_eq!(games.tabs(), [tab("red", "Failed", false), tab("blue", "", true)]);
    assert_eq!(games.offered(), ["blue (client)"]);
    assert_eq!(games.picked(), key("blue"));
    assert_eq!(games.text("inspector-game"), "Game: blue");
    games.assert_keyboard(frame, "the game shown now has it");
    games.keys(&[("KeyW", false)]);
    games.keys(&[("KeyE", true)]);
    let blue = games.heard("blue");
    assert!(!holds(&blue, "KeyW") && holds(&blue, "KeyE"), "{blue:?}");
    assert!(!holds(&games.heard("red"), "KeyE"));
    games.finish();
}

#[test]
fn a_game_that_ends_unseen_moves_neither_the_focus_nor_the_keyboard() {
    let mut games = Games::play("duel");
    let filter = games.focus_the_filter();

    games.end("blue");

    assert_eq!(games.focus(), "red");
    assert_eq!(games.tabs(), [tab("red", "", true), tab("blue", "Failed", false)]);
    assert_eq!(games.offered(), ["red (client)"]);
    assert_eq!(games.picked(), key("red"));
    games.assert_keyboard(filter, "the person was typing there");
    games.finish();
}

/// Whether the frame draws the last picture it was given.
fn draws_a_picture(games: &Games) -> bool {
    let surface = games.named("game-surface");
    let store = games.app.world.resource::<UIDocumentStore>();
    let document = store.get(games.entity).unwrap();
    let node = document.resolve(&games.app.world, surface).unwrap();
    document.style(&games.app.world, node).visibility != acacia_ui_style::Visibility::Hidden
}

#[test]
fn the_picker_shows_any_running_game_and_one_without_a_window_has_no_picture() {
    let mut games = Games::play("trio");
    assert_eq!(games.offered(), ["red (client)", "server (server)", "blue (client)"]);
    assert_eq!(games.picked(), key("red"));
    let picker = games.named("hierarchy-game");
    assert_eq!(
        tooltips::hint(&mut games.app, games.entity, picker).as_deref(),
        Some("Show the world of one game")
    );
    assert!(draws_a_picture(&games));
    assert_eq!(games.text("game-empty"), "Waiting for a game frame.");

    games.pick("server");

    assert_eq!(games.focus(), "server");
    assert_eq!(games.picked(), key("server"));
    assert_eq!(games.text("inspector-game"), "Game: server");
    assert_eq!(games.tabs(), [tab("red", "", false), tab("blue", "", false)]);
    assert!(!draws_a_picture(&games), "the last picture of red is gone");
    assert!(games.shown("game-empty"));
    assert_eq!(games.text("game-empty"), NO_PICTURE);
    assert_eq!(games.text("game-camera-status"), NO_PICTURE);
    let frame = games.named("game-input");
    assert_ne!(
        press_focus::focused(&games.app),
        Some(frame),
        "the picker leaves the keyboard in the Hierarchy"
    );

    for game in ["server", "red", "blue"] {
        games.heard(game);
    }
    games.click_on(frame);
    games.keys(&[("KeyW", true)]);
    games.keys(&[("KeyW", false)]);
    for game in ["server", "red", "blue"] {
        let heard = games.heard(game);
        assert!(heard.is_empty(), "{game} heard {heard:?}");
    }

    games.pick("blue");
    assert_eq!(games.focus(), "blue");
    assert!(draws_a_picture(&games));
    assert_eq!(games.text("game-empty"), "Waiting for a game frame.");
    games.finish();
}

#[test]
fn a_selected_node_stays_selected_in_the_next_game_that_holds_it() {
    let mut games = Games::ready("duel");
    let [shared, lost] = games.session(|session| {
        [(); 2].map(|()| {
            session.clear_selection();
            assert!(session.create_node().is_success());
            session.snapshot().selected_node_id
        })
    });
    games.enter();
    games.session(|session| {
        session.set_play_world_view(Some(PlayWorldView::default()));
        session.step_play_mode(1).unwrap();
    });
    if let Some(world) = games.game("blue").world.lock().unwrap().as_mut() {
        world.nodes.retain(|node| node.id.to_string() != lost);
    }
    let select = |games: &mut Games, ids: &[&String]| {
        let ids: Vec<String> = ids.iter().copied().cloned().collect();
        games.session(move |session| assert!(session.select_nodes(&ids).is_success()));
    };
    let selected = |games: &Games| games.thread.handle().read().snapshot.selected_node_ids.clone();
    let listed = |games: &Games, id: &String| {
        let rows = activity::rows(&games.app, games.entity, "nodes");
        rows.iter().any(|row| row.key == UISelectionKey::Text(id.clone()))
    };

    select(&mut games, &[&lost, &shared]);
    assert!(listed(&games, &lost) && listed(&games, &shared));
    games.click_tab("blue");
    assert_eq!(selected(&games), std::slice::from_ref(&shared));
    assert!(!listed(&games, &lost) && listed(&games, &shared), "the rows are blue's");

    games.click_tab("red");
    select(&mut games, &[&lost]);
    games.click_tab("blue");
    assert!(selected(&games).is_empty());
    assert!(games.thread.handle().read().snapshot.inspector_target_id.is_empty());
    games.finish();
}

#[test]
fn the_inspector_names_the_game_a_node_is_of() {
    let mut games = Games::ready("duel");
    games.session(|session| assert!(session.create_node().is_success()));
    assert!(!games.shown("inspector-game"));

    games.enter();

    assert!(games.shown("inspector-game"));
    assert_eq!(games.text("inspector-game"), "Game: red");
    let [x, y, width, height] = games.rect("inspector-game");
    let [panel_x, panel_y, panel_width, _] = games.rect("inspector-panel");
    assert_eq!([x, y, width], [panel_x, panel_y, panel_width], "it heads the panel");
    assert!(height > 0.0);

    games.click_tab("blue");
    assert_eq!(games.text("inspector-game"), "Game: blue");

    games.session(|session| assert!(session.select_project_settings().is_success()));
    assert!(!games.shown("inspector-game"), "the settings are the project's");
    games.stop();
    assert!(!games.shown("inspector-game"));
    games.finish();
}

/// The platform reports `events` for the editor's window in one frame.
fn compose(games: &mut Games, events: &[WindowTextEvent]) {
    let mut frames = games.app.world.resource_mut::<WindowInputFrames>();
    for event in events {
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::Text(event.clone()),
        });
    }
    run_until_idle(&mut games.app);
}

/// The text the game `name` heard since the last call.
fn text_heard(games: &Games, name: &str) -> Vec<PlayInput> {
    let heard = games.heard(name).into_iter();
    heard
        .filter(|input| matches!(input, PlayInput::Text(_) | PlayInput::Composition(_)))
        .collect()
}

#[test]
fn the_text_a_person_composes_ends_in_the_game_it_began_in() {
    let mut games = Games::ready("duel");
    *games.backend.text_input.lock().unwrap() = PlayTextInput {
        enabled: true,
        candidate_area: None,
    };
    games.enter();
    games.step();
    let takes_text = |games: &Games| {
        let windows = games.app.world.resource::<Windows>();
        windows.get(PRIMARY_WINDOW_ID).unwrap().text_input_enabled
    };
    assert!(takes_text(&games));
    let update = WindowTextEvent::CompositionUpdated {
        text: "に".into(),
        selection: None,
    };
    compose(&mut games, &[WindowTextEvent::CompositionStarted, update]);
    text_heard(&games, "red");

    let blue = games.item("game-tabs", "blue", "game-tab");
    let point = hierarchy::center(&games.app, games.entity, blue);
    pointer_frame(&mut games.app, point, true);
    let mut frames = games.app.world.resource_mut::<WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &[]);
    let mut switches = Vec::new();
    for _ in 0..6 {
        for command in host_frame(&mut games.app) {
            if let WindowCommand::SetTextInputEnabled { enabled, .. } = command {
                switches.push(enabled);
            }
        }
    }

    assert_eq!(games.focus(), "blue");
    assert_eq!(switches, [false, true], "the input method starts over for blue");
    assert!(takes_text(&games));
    assert_eq!(
        text_heard(&games, "red"),
        [PlayInput::Composition(PlayComposition::Ended)]
    );

    let rest = [
        WindowTextEvent::Committed("に".into()),
        WindowTextEvent::CompositionEnded,
    ];
    compose(&mut games, &rest);
    assert!(
        text_heard(&games, "blue").is_empty(),
        "what was composed for red is not blue's"
    );
    compose(
        &mut games,
        &[
            WindowTextEvent::CompositionStarted,
            WindowTextEvent::Committed("青".into()),
            WindowTextEvent::CompositionEnded,
        ],
    );
    assert_eq!(
        text_heard(&games, "blue"),
        [
            PlayInput::Composition(PlayComposition::Started),
            PlayInput::Text("青".into()),
            PlayInput::Composition(PlayComposition::Ended),
        ]
    );
    assert!(text_heard(&games, "red").is_empty());
    games.finish();
}
