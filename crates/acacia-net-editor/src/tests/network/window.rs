use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use acacia_editor_protocol::routes::api;
use acacia_editor_rs::native::{EditorDomOp, HostRequest, PresentationOperation, PresentationUIEvent};
use acacia_editor_rs::ui::{
    UIActionModifiers, UIActionPayloadData, UIBindingId, UICollectionFieldId, UICollectionId, UICommandError,
    UIDispatchPhase, UIEventId, UIEventKey, UIEventPhase, UIPointerButton, UIPointerButtons, UIPointerFacts,
    UIPointerId, UIPointerType, engine, event_codec,
};
use acacia_editor_rs::{DeclaredEditorWindow, LinkedEditorSession, LinkedEditors, Value, json};
use acacia_engine_packages::{editor_plugins_for_packages, resolve_engine_packages};
use acacia_net::inspection::{NetConnectionSnapshot, NetLinkConditionsSnapshot};
use acacia_ui_core::UINodeDocument;
use acacia_ui_core::node_document::{UIBindingKind, UINodeKind};

use super::*;
use crate::network::play::{FakePlay, server_and_client};

const WINDOW: &str = <NetworkWindow as DeclaredEditorWindow>::ID;
const GAMES: &str = "network-games";
const NO_PLAY: &str = "Start Play to see the network session of each game.";

/// What the window wrote to its document.
#[derive(Default)]
struct Written {
    instance: u64,
    bindings: BTreeMap<UIBindingId, UIValue>,
    collections: BTreeMap<UICollectionId, Vec<UICollectionRecord>>,
    writes: usize,
}

impl Written {
    fn apply(&mut self, op: EditorDomOp) {
        self.writes += 1;
        match op {
            EditorDomOp::ApplyBindings { writes, .. } => {
                self.bindings
                    .extend(writes.into_iter().map(|write| (write.binding, write.value)));
            }
            EditorDomOp::ReplaceCollection {
                collection, records, ..
            } => {
                self.collections.insert(collection, records);
            }
            other => panic!("the window has no use for {other:?}"),
        }
    }
}

/// An editor with the window over a Play.
struct Editor {
    linked: LinkedEditorSession,
    play: Rc<RefCell<FakePlay>>,
    written: Rc<RefCell<Written>>,
    events: Rc<RefCell<Vec<PresentationUIEvent>>>,
    now: Cell<f64>,
}

impl Editor {
    /// An editor whose window has mounted its document but captured nothing.
    fn new(play: FakePlay) -> Self {
        let play = Rc::new(RefCell::new(play));
        let written = Rc::new(RefCell::new(Written {
            instance: 1,
            ..Written::default()
        }));
        let events = Rc::new(RefCell::new(Vec::new()));
        let (asked, presented, played) = (Rc::clone(&play), Rc::clone(&written), Rc::clone(&events));
        let tokens = Cell::new(1_u64 << 62);
        let host = Box::new(move |request| match request {
            HostRequest::Editor { api, arguments } => asked.borrow_mut().answer(&api, &arguments),
            HostRequest::ClaimToken => Ok(json!(tokens.replace(tokens.get() + 1))),
            HostRequest::Presentation { operation, .. } => match operation {
                PresentationOperation::TakeEvents => Ok(json!(played.take())),
                PresentationOperation::DocumentInstance => Ok(json!(presented.borrow().instance)),
                PresentationOperation::Apply { op } => {
                    presented.borrow_mut().apply(op);
                    Ok(json!(Ok::<(), UICommandError>(())))
                }
                other => Err(format!("the window has no use for {other:?}")),
            },
            HostRequest::PluginFunction { .. } => Err("this editor links no other plugin".into()),
        });
        let linked = LinkedEditorSession::default();
        let failures = linked
            .initialize(
                &BTreeSet::from([crate::PLUGIN_NAME.to_owned()]),
                None,
                &Value::Null,
                host,
            )
            .unwrap();
        assert_eq!(failures, json!([]));
        let editor = Self {
            linked,
            play,
            written,
            events,
            now: Cell::new(0.0),
        };
        editor.call("windowOpen", json!(WINDOW));
        editor.call("windowVisibility", json!([WINDOW]));
        editor.present();
        editor.call("windowUpdate", json!(0.0));
        editor
    }

    /// The same after its first capture.
    fn captured(play: FakePlay) -> Self {
        let editor = Self::new(play);
        assert!(editor.wait(500.0));
        editor
    }

    fn call(&self, operation: &str, arguments: Value) -> Value {
        self.linked
            .call(operation, &arguments)
            .unwrap_or_else(|failure| panic!("{operation}: {failure}"))
    }

    /// Tell the window that Play changed to `mode`, as the editor does.
    fn change_play(&self, mode: &'static str) {
        self.play.borrow_mut().mode = mode;
        let event = json!({ "kind": "playModeChanged", "state": mode });
        assert_eq!(self.call("event", event), json!([]));
    }

    fn present(&self) {
        self.call("windowPresent", json!({ WINDOW: 1 }));
    }

    /// Let `milliseconds` pass and say whether the window was updated then.
    fn wait(&self, milliseconds: f64) -> bool {
        self.now.set(self.now.get() + milliseconds);
        self.call("windowUpdate", json!(self.now.get())) == json!(true)
    }

    fn act(&self, id: &str, item: Option<UICollectionKey>, key: UIEventKey, payload: &UIActionPayloadData) {
        let entity = UIEvent::new("", false, false).target();
        let event = engine::event_from_action(engine::UIActionEventInit {
            canvas: entity,
            frame: 1,
            sequence: 1,
            window: 1,
            target: entity,
            current_target: entity,
            dispatch_phase: UIDispatchPhase::Target,
            key,
            modifiers: UIActionModifiers::EMPTY,
            authored_id: id.to_owned(),
            collection_view: item.is_some().then_some(entity),
            collection_key: item,
            payload,
        })
        .unwrap();
        self.events.borrow_mut().push(PresentationUIEvent {
            frame: 1,
            sequence: 1,
            wire: event_codec::encode_ui_event(&event).unwrap(),
        });
        self.present();
    }

    fn point(&self, id: &str, item: Option<UICollectionKey>, key: UIEventKey) {
        let facts = UIPointerFacts {
            pointer: UIPointerId::new(1),
            pointer_type: UIPointerType::Mouse,
            button: UIPointerButton::Primary,
            buttons: UIPointerButtons::PRIMARY,
            window_x: 0.0,
            window_y: 0.0,
            delta_x: 0.0,
            delta_y: 0.0,
            pressure: 1.0,
            click_count: 1,
        };
        self.act(id, item, key, &UIActionPayloadData::Pointer(facts));
    }

    fn click(&self, id: &str) {
        self.point(id, None, UIEventId::Click.at(UIEventPhase::End));
    }

    fn click_item(&self, id: &str, item: UICollectionKey) {
        self.point(id, Some(item), UIEventId::Click.at(UIEventPhase::End));
    }

    fn enter(&self, id: &str, property: UIPropertyId, value: UIValue) {
        self.act(
            id,
            None,
            UIEventKey::input(property),
            &UIActionPayloadData::Value(value),
        );
    }

    /// What went wrong in the window since the last call.
    fn failures(&self) -> Value {
        self.call("windowCapture", Value::Null)["failures"].take()
    }

    fn text(&self, binding: &str) -> String {
        match self.written.borrow().bindings.get(&UIBindingId::from_name(binding)) {
            Some(UIValue::Text(text)) => text.clone(),
            other => panic!("{binding} is {other:?}"),
        }
    }

    fn flag(&self, binding: &str) -> bool {
        match self.written.borrow().bindings.get(&UIBindingId::from_name(binding)) {
            Some(UIValue::Boolean(flag)) => *flag,
            other => panic!("{binding} is {other:?}"),
        }
    }

    /// The `field` of each record in `collection`.
    fn items(&self, collection: &str, field: &str) -> Vec<String> {
        let field = UICollectionFieldId::from_name(field);
        self.written.borrow().collections[&UICollectionId::from_name(collection)]
            .iter()
            .map(|record| {
                let value = record.fields.iter().find(|written| written.field == field);
                match value.map(|written| &written.value) {
                    Some(UIValue::Text(text)) => text.clone(),
                    other => panic!("{collection} has {other:?}"),
                }
            })
            .collect()
    }

    fn simulated(&self, game: &str) -> NetLinkConditionsSnapshot {
        self.play.borrow_mut().game(game).inspection().link_conditions
    }
}

/// A server and a client with something to show in every part of the window.
fn full_play() -> FakePlay {
    let mut games = server_and_client();
    games[0].inspection().engine_events_dropped = 1;
    games[0].inspection().connections = vec![NetConnectionSnapshot {
        id: 4,
        address: "127.0.0.1:7777".parse().unwrap(),
        transport: None,
    }];
    games[0].count(10, 20);
    FakePlay::new(games)
}

fn game(name: &str) -> UICollectionKey {
    UICollectionKey::Text(name.to_owned())
}

fn document() -> UINodeDocument {
    let plugins = BTreeSet::from([crate::PLUGIN_NAME.to_owned()]);
    let bytes = LinkedEditorSession::default()
        .package_asset(&plugins, DOCUMENT)
        .unwrap();
    UINodeDocument::from_node_bytes(bytes).unwrap().1
}

#[test]
fn the_document_binds_what_the_window_writes_and_nothing_else() {
    let document = document();
    let editor = Editor::captured(full_play());
    editor.click("network-apply");
    let written = editor.written.borrow();

    let bound: BTreeMap<_, _> = document.binding_slots.iter().map(|slot| (slot.id, slot.kind)).collect();
    let kinds: BTreeMap<_, _> = written
        .bindings
        .iter()
        .map(|(binding, value)| {
            let kind = match value {
                UIValue::Boolean(_) => UIBindingKind::Boolean,
                UIValue::Text(_) => UIBindingKind::Text,
                other => panic!("the window writes no {other:?}"),
            };
            (*binding, kind)
        })
        .collect();
    assert_eq!(kinds, bound);

    let views: BTreeSet<_> = document.collection_views.iter().map(|view| view.collection).collect();
    assert_eq!(written.collections.keys().copied().collect::<BTreeSet<_>>(), views);
    let read: BTreeSet<_> = document.collection_fields.iter().map(|field| field.id).collect();
    let fields: BTreeSet<_> = written
        .collections
        .values()
        .map(|records| records.first().expect("each collection has a record"))
        .flat_map(|record| record.fields.iter().map(|field| field.field))
        .collect();
    assert_eq!(fields, read);
}

#[test]
fn the_document_has_each_control_and_says_how_long_a_link_lasts() {
    let document = document();
    let mut ids = BTreeSet::new();
    let mut texts = String::new();
    for node in &document.nodes {
        match &node.kind {
            UINodeKind::Element(element) => ids.extend(element.dom_id.as_deref()),
            UINodeKind::Text(text) => texts.push_str(text),
        }
    }

    for id in [
        "network-game",
        "network-all-games",
        "network-latency",
        "network-jitter",
        "network-loss",
        "network-apply",
        "network-common-link",
    ] {
        assert!(ids.contains(id), "{id} is not in {ids:?}");
    }
    assert!(
        texts.contains("This lasts until the session of the game starts again."),
        "{texts}"
    );
    for field in LinkField::ALL {
        assert!(texts.contains(field.key()), "{} is not in the document", field.key());
    }
}

#[test]
fn the_window_is_there_with_networking_and_not_without_it() {
    for (enabled, there) in [(crate::PACKAGE, true), ("acacia-http", false)] {
        let packages = resolve_engine_packages([enabled]).unwrap();
        let plugins = editor_plugins_for_packages(packages.enabled().iter().map(String::as_str));

        let declared = LinkedEditorSession::default().declarations(&plugins).unwrap();

        let window = declared["windows"]
            .as_array()
            .expect("the windows of the declarations")
            .iter()
            .find(|window| window["id"] == WINDOW);
        assert_eq!(window.is_some(), there, "{enabled}: {declared}");
        if let Some(window) = window {
            assert_eq!(window["title"], "Network");
            assert_eq!(window["category"], "Networking");
        }
    }
}

#[test]
fn a_game_is_captured_while_the_window_is_visible_and_twice_a_second() {
    let editor = Editor::new(full_play());
    let captures = || {
        let asked = editor.play.borrow_mut().asked();
        asked
            .iter()
            .filter(|(route, game)| route == api::EDITOR_SESSION_PLAY_INSPECT && game == "server")
            .count()
    };
    assert_eq!(captures(), 0);

    let updates = (0..100).filter(|_| editor.wait(10.0)).count();
    assert_eq!((updates, captures()), (2, 2));

    editor.call("windowVisibility", json!([]));
    assert!(!editor.wait(1_000.0));
    assert_eq!(captures(), 0);
}

#[test]
fn nothing_is_asked_until_play_starts() {
    let mut play = full_play();
    play.mode = "Edit";
    let editor = Editor::captured(play);
    editor.play.borrow_mut().asked();

    assert!(editor.wait(500.0));
    assert_eq!(editor.play.borrow_mut().asked(), []);

    editor.change_play("Playing");
    assert_eq!(editor.play.borrow_mut().asked(), [], "the next capture is soon enough");
    assert!(editor.wait(500.0));
    assert_eq!(editor.items(GAMES, "name"), ["server", "client"]);
}

#[test]
fn a_capture_is_shown_once_in_each_mounted_document() {
    let editor = Editor::captured(full_play());
    assert_eq!(editor.items(GAMES, "name"), ["server", "client"]);
    assert_eq!(editor.items(GAMES, "mark"), ["!", ""]);
    assert_eq!(editor.items(GAMES, "class"), ["chosen trouble", ""]);
    assert_eq!(editor.text("network_details_game"), "server");
    assert_eq!(editor.items("network-connections", "transport"), ["-"]);
    assert_eq!(editor.items("network-counters", "mark"), ["!", "", ""]);
    assert_eq!(editor.items("network-counters", "class"), ["trouble", "", ""]);
    assert_eq!(editor.items("network-common-links", "numbers")[0], "not simulated");

    assert!(editor.wait(500.0), "the second capture gives the rates");
    assert_eq!(editor.items(GAMES, "received"), ["0 B/s", "0 B/s"]);
    let writes = editor.written.borrow().writes;
    assert!(editor.wait(500.0));
    assert_eq!(editor.written.borrow().writes, writes, "nothing changed");

    *editor.written.borrow_mut() = Written {
        instance: 2,
        ..Written::default()
    };
    assert!(editor.wait(500.0));
    assert_eq!(editor.items(GAMES, "name"), ["server", "client"]);
}

#[test]
fn nothing_is_written_before_the_document_is_mounted() {
    let editor = Editor::new(full_play());
    editor.written.borrow_mut().instance = 0;

    assert!(editor.wait(500.0));

    assert_eq!(editor.written.borrow().writes, 0);
}

#[test]
fn the_parts_without_content_are_hidden() {
    let mut play = full_play();
    play.mode = "Edit";
    let editor = Editor::captured(play);
    let hidden = |editor: &Editor| {
        ["network_games_hidden", "network_details_hidden", "network_link_hidden"].map(|binding| editor.flag(binding))
    };
    assert_eq!(
        (editor.text("network_note").as_str(), hidden(&editor)),
        (NO_PLAY, [true; 3])
    );

    editor.change_play("Playing");
    editor.wait(500.0);
    assert_eq!(
        (editor.text("network_note").as_str(), hidden(&editor)),
        ("", [false; 3])
    );
    let lists =
        |editor: &Editor| ["network_connections_hidden", "network_counters_hidden"].map(|binding| editor.flag(binding));
    assert_eq!(lists(&editor), [false; 2]);

    editor.click_item("network-game", game("client"));
    assert_eq!(
        lists(&editor),
        [true; 2],
        "the client has neither connections nor counts"
    );
}

#[test]
fn a_click_on_a_row_opens_its_game() {
    let editor = Editor::captured(full_play());

    editor.point(
        "network-game",
        Some(game("client")),
        UIEventId::Press.at(UIEventPhase::Start),
    );
    assert_eq!(editor.text("network_details_game"), "server", "a press is no click");
    editor.click_item("network-game", game("client"));

    assert_eq!(editor.text("network_details_game"), "client");
    assert_eq!(editor.items(GAMES, "class"), ["trouble", "chosen"]);
    assert_eq!(editor.text("network_target"), "Apply to client");
}

#[test]
fn the_typed_link_is_applied_to_the_chosen_game_and_then_to_all() {
    let editor = Editor::captured(full_play());
    for (id, text) in FIELD_IDS.into_iter().zip(["40", "7", "2.5"]) {
        editor.enter(id, UIPropertyId::TEXT, UIValue::Text(text.to_owned()));
    }
    editor.enter("network-loss", UIPropertyId::CHECKED, UIValue::Boolean(true));
    assert_eq!(
        ["network_latency", "network_jitter", "network_loss"].map(|binding| editor.text(binding)),
        ["40", "7", "2.5"]
    );
    let press = UIEventId::Press.at(UIEventPhase::Start);
    editor.point("network-apply", None, press);
    assert_eq!(editor.play.borrow_mut().commanded(), [""; 0], "a press is no click");

    editor.click("network-apply");

    let link = NetLinkConditionsSnapshot {
        latency_ms: 40,
        jitter_ms: 7,
        loss_percent: 2.5,
    };
    assert_eq!(editor.simulated("server"), link);
    assert_eq!(editor.simulated("client"), NetLinkConditionsSnapshot::default());
    assert_eq!(editor.items("network-answers", "game"), ["server"]);
    assert_eq!(editor.items("network-answers", "text"), ["40 ms ± 7 ms, 2.5 % loss"]);

    editor.point("network-all-games", None, press);
    assert!(!editor.flag("network_all_games"), "a press is no click");
    editor.click("network-all-games");
    assert!(editor.flag("network_all_games"));
    editor.click("network-apply");
    assert_eq!(editor.simulated("client"), link);
    assert_eq!(editor.items("network-answers", "class"), ["", ""]);
}

#[test]
fn a_refused_value_is_marked_beside_its_field() {
    let mut play = full_play();
    play.game("server").refuses = Some("the game says: `net.sim.jitter` needs less");
    let editor = Editor::captured(play);

    editor.click("network-apply");

    let classes = ["network_latency_class", "network_jitter_class", "network_loss_class"];
    assert_eq!(classes.map(|binding| editor.text(binding)), ["", "refused", ""]);
    assert_eq!(editor.text("network_jitter_note"), "`net.sim.jitter` needs less");
    assert_eq!(editor.items("network-answers", "class"), ["refused"]);
}

#[test]
fn a_click_on_a_common_link_applies_it() {
    let editor = Editor::captured(full_play());
    let bad = UICollectionKey::Integer(4);

    editor.point(
        "network-common-link",
        Some(bad.clone()),
        UIEventId::Press.at(UIEventPhase::Start),
    );
    assert_eq!(editor.play.borrow_mut().commanded(), [""; 0], "a press is no click");
    editor.click_item("network-common-link", bad);

    assert_eq!(editor.simulated("server"), COMMON_LINKS[4].conditions);
    assert_eq!(editor.text("network_latency"), "150");
}

#[test]
fn a_route_that_fails_is_reported_and_leaves_the_last_view() {
    let editor = Editor::captured(full_play());
    editor.click("network-apply");
    assert_eq!(editor.failures(), json!([]));
    let writes = editor.written.borrow().writes;

    editor.change_play("Paused");
    editor.play.borrow_mut().broken = Some("the session is gone");
    assert!(editor.wait(500.0));

    let failures = editor.failures();
    let [failure] = failures.as_array().expect("a list").as_slice() else {
        panic!("{failures}");
    };
    assert!(failure.as_str().unwrap().contains("the session is gone"), "{failure}");
    assert_eq!(editor.written.borrow().writes, writes);
}
