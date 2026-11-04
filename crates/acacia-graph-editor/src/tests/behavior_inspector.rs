//! The inspector's reading and deciding, over routes answered here. The window it draws on opens
//! through the editor host's tests, and its answers come from a real session in theirs.

use std::cell::RefCell;

use acacia_behavior::authoring::{
    BehaviorGraphDescriptorKeys as Keys, BehaviorGraphSchema, BehaviorTaskCatalog,
    authored_revision,
};
use acacia_behavior::inspection::{BehaviorCommand, BehaviorRecord, ConditionRecord};
use acacia_editor_rs::{Value, json};
use acacia_graph::{GraphDocument, GraphSchemaProvider, GraphValue, descriptor};
use base64::{Engine, engine::general_purpose::STANDARD};

use super::model::{BehaviorInspection, RowSelection};
use crate::inspector_lines::{InspectorLine, section};

const SESSION: &str = "11111111-1111-4111-8111-111111111111";
const NEXT_SESSION: &str = "33333333-3333-4333-8333-333333333333";
const ENTITY: &str = "22222222-2222-4222-8222-222222222222";
const NODE: &str = "44444444-4444-4444-8444-444444444444";

#[derive(Default)]
struct Game {
    session: Option<String>,
    refusal: Option<String>,
    command_refusal: Option<String>,
    forced: Option<bool>,
    records: Vec<Value>,
    document: Option<GraphDocument>,
    commands: Vec<BehaviorCommand>,
    revealed: Vec<(String, String)>,
}

impl Game {
    fn playing(records: Vec<Value>, document: Option<GraphDocument>) -> RefCell<Self> {
        RefCell::new(Self {
            session: Some(SESSION.to_owned()),
            records,
            document,
            ..Self::default()
        })
    }
}

fn routes(cell: &RefCell<Game>) -> impl Fn(&str, Value) -> Result<Value, String> + '_ {
    move |route, arguments| {
        let mut game = cell.borrow_mut();
        Ok(match route.rsplit('.').next().unwrap() {
            "Session" => json!({ "session": game.session }),
            "Inspect" => {
                assert_eq!(arguments["session"].as_str(), game.session.as_deref());
                assert_eq!(arguments["domain"], "acacia.behavior");
                match &game.refusal {
                    Some(detail) => json!({ "status": "unavailable", "detail": detail }),
                    None => {
                        let mut records = vec![brain(game.forced)];
                        records.extend(game.records.iter().cloned());
                        json!({ "status": "ok", "frame": 12, "records": records })
                    }
                }
            }
            "Command" => {
                let bytes = STANDARD
                    .decode(arguments["command"].as_str().unwrap())
                    .unwrap();
                let command: BehaviorCommand = serde_json::from_slice(&bytes).unwrap();
                let BehaviorCommand::ForceCondition { value, .. } = &command;
                if game.command_refusal.is_none() {
                    game.forced = *value;
                }
                game.commands.push(command);
                match &game.command_refusal {
                    Some(detail) => json!({ "status": "unavailable", "detail": detail }),
                    None => json!({ "status": "ok", "records": [] }),
                }
            }
            "FindDocument" => match &game.document {
                Some(document) => json!({ "assetId": "asset", "document": document }),
                None => Value::Null,
            },
            "RevealNode" => {
                game.revealed.push((
                    arguments["graph"].as_str().unwrap().to_owned(),
                    arguments["node"].as_str().unwrap().to_owned(),
                ));
                Value::Null
            }
            other => panic!("the inspector has no business with {other}"),
        })
    }
}

fn encoded(record: &BehaviorRecord) -> String {
    STANDARD.encode(serde_json::to_vec(record).unwrap())
}

fn identified(record: &BehaviorRecord, document: &GraphDocument) -> Value {
    json!({
        "entity": ENTITY,
        "graph": document.id.to_string(),
        "revision": authored_revision(document).unwrap(),
        "execution": 9,
        "sourceNode": NODE,
        "payload": encoded(record),
    })
}

fn brain(forced: Option<bool>) -> Value {
    json!({
        "entity": ENTITY,
        "graph": null,
        "revision": null,
        "execution": null,
        "sourceNode": null,
        "payload": encoded(&BehaviorRecord::Brain {
            instance: 5,
            status: "running".to_owned(),
            phase: "active".to_owned(),
            paused: false,
            conditions: vec![ConditionRecord {
                leaf: 3,
                name: "Ready".to_owned(),
                forced,
            }],
        }),
    })
}

fn state() -> BehaviorRecord {
    BehaviorRecord::State {
        instance: 5,
        region: "Gameplay".to_owned(),
        state: "Grounded".to_owned(),
    }
}

fn history(sequence: u64) -> BehaviorRecord {
    BehaviorRecord::History {
        instance: 5,
        sequence,
        event: "task_exited".to_owned(),
        detail: "Strike".to_owned(),
        status: Some("failure".to_owned()),
        cause: Some("completed".to_owned()),
    }
}

/// A document as the running brain's was compiled from.
fn document() -> GraphDocument {
    BehaviorGraphSchema::new(BehaviorTaskCatalog::absent())
        .schema()
        .template(&descriptor(Keys::TEMPLATE_STATE_MACHINE).unwrap().key)
        .unwrap()
        .document
        .clone()
}

/// The same document after an edit the running brain never saw.
fn edited(mut document: GraphDocument) -> GraphDocument {
    let state = descriptor(Keys::NODE_STATE).unwrap().key;
    let name = descriptor(Keys::PROPERTY_NAME).unwrap().key;
    let node = document
        .nodes
        .iter_mut()
        .find(|node| node.kind.key == state)
        .unwrap();
    node.properties
        .insert(name, GraphValue::String("Renamed".to_owned()));
    document
}

#[test]
fn nothing_is_shown_while_nothing_plays() {
    let game = RefCell::new(Game::default());
    let mut inspection = BehaviorInspection::default();

    inspection.refresh(&routes(&game)).unwrap();

    assert_eq!(inspection.status(), "Not playing.");
    assert!(inspection.rows().is_empty());
    assert!(inspection.conditions().is_empty());
}

#[test]
fn an_answer_reads_as_rows_with_the_newest_history_first() {
    let source = document();
    let game = Game::playing(
        vec![
            identified(&state(), &source),
            identified(&history(1), &source),
            identified(&history(2), &source),
        ],
        Some(source),
    );
    let mut inspection = BehaviorInspection::default();

    inspection.refresh(&routes(&game)).unwrap();

    assert_eq!(inspection.status(), "Frame 12");
    assert_eq!(inspection.rows()[0].text, "Brain 5: running, active");
    assert_eq!(inspection.rows()[0].execution, None);
    assert_eq!(
        inspection.rows()[1].text,
        "  Gameplay: Grounded (execution 9)"
    );
    assert_eq!(inspection.rows()[1].execution, Some(9));
    assert_eq!(inspection.rows()[1].source_node(), Some(NODE));
    assert_eq!(
        inspection
            .history()
            .iter()
            .map(InspectorLine::text)
            .collect::<Vec<_>>(),
        [
            "2 brain 5: task_exited Strike failure completed (execution 9)",
            "1 brain 5: task_exited Strike failure completed (execution 9)",
        ]
    );
    assert_eq!(inspection.conditions()[0].text, "Ready: live");
}

#[test]
fn a_session_that_cannot_answer_says_why_and_shows_nothing_old() {
    let source = document();
    let game = Game::playing(vec![identified(&state(), &source)], None);
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();
    assert_eq!(inspection.rows().len(), 2);

    game.borrow_mut().refusal = Some("no provider for acacia.behavior".to_owned());
    inspection.refresh(&routes(&game)).unwrap();

    assert_eq!(inspection.status(), "no provider for acacia.behavior");
    assert!(inspection.rows().is_empty());
    assert!(inspection.conditions().is_empty());
}

#[test]
fn leaving_play_clears_what_the_session_showed() {
    let source = document();
    let game = Game::playing(vec![identified(&state(), &source)], None);
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();

    game.borrow_mut().session = None;
    inspection.refresh(&routes(&game)).unwrap();

    assert_eq!(inspection.status(), "Not playing.");
    assert!(inspection.rows().is_empty());
}

#[test]
fn selecting_a_row_shows_its_authored_node() {
    let source = document();
    let graph = source.id.to_string();
    let game = Game::playing(vec![identified(&state(), &source)], Some(source));
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();
    let row = inspection.rows()[1].clone();

    assert_eq!(
        inspection.select(&row, &routes(&game)),
        Ok(RowSelection::Shown)
    );

    assert_eq!(game.borrow().revealed, [(graph, NODE.to_owned())]);
    assert_eq!(inspection.notice(), "");
}

#[test]
fn a_history_entry_navigates_as_a_row_does() {
    let source = document();
    let graph = source.id.to_string();
    let game = Game::playing(vec![identified(&history(1), &source)], Some(source));
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();
    let row = inspection.history()[0].clone();

    assert_eq!(
        inspection.select(&row, &routes(&game)),
        Ok(RowSelection::Shown)
    );

    assert_eq!(game.borrow().revealed, [(graph, NODE.to_owned())]);
}

#[test]
fn a_row_from_an_ended_session_moves_nothing() {
    let source = document();
    let game = Game::playing(vec![identified(&state(), &source)], Some(source));
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();
    let row = inspection.rows()[1].clone();

    game.borrow_mut().session = Some(NEXT_SESSION.to_owned());

    assert_eq!(
        inspection.select(&row, &routes(&game)),
        Ok(RowSelection::OldSession)
    );
    assert!(game.borrow().revealed.is_empty());
    assert!(inspection.notice().contains("has ended"));
}

#[test]
fn a_row_of_an_older_revision_moves_nothing() {
    let source = document();
    let game = Game::playing(vec![identified(&state(), &source)], Some(edited(source)));
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();
    let row = inspection.rows()[1].clone();

    assert_eq!(
        inspection.select(&row, &routes(&game)),
        Ok(RowSelection::OldRevision)
    );
    assert!(game.borrow().revealed.is_empty());
    assert!(inspection.notice().contains("older revision"));
}

#[test]
fn moving_a_node_keeps_the_revision_a_row_was_read_from() {
    let source = document();
    let mut moved = source.clone();
    moved.nodes[0].position = [640.0, 480.0];
    let game = Game::playing(vec![identified(&state(), &source)], Some(moved));
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();
    let row = inspection.rows()[1].clone();

    assert_eq!(
        inspection.select(&row, &routes(&game)),
        Ok(RowSelection::Shown)
    );
}

#[test]
fn a_row_without_an_authored_node_moves_nothing() {
    let game = Game::playing(Vec::new(), None);
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();
    let row = inspection.rows()[0].clone();

    assert_eq!(
        inspection.select(&row, &routes(&game)),
        Ok(RowSelection::NoSource)
    );
    assert!(game.borrow().revealed.is_empty());
}

#[test]
fn a_row_whose_document_is_gone_moves_nothing() {
    let source = document();
    let game = Game::playing(vec![identified(&state(), &source)], None);
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();
    let row = inspection.rows()[1].clone();

    assert_eq!(
        inspection.select(&row, &routes(&game)),
        Ok(RowSelection::NoDocument)
    );
    assert!(game.borrow().revealed.is_empty());
}

#[test]
fn a_condition_steps_through_forced_values_and_back_to_live() {
    let game = Game::playing(Vec::new(), None);
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();

    for (expected, text) in [
        (Some(true), "Ready: forced true"),
        (Some(false), "Ready: forced false"),
        (None, "Ready: live"),
    ] {
        inspection.toggle_condition(0, &routes(&game)).unwrap();
        assert_eq!(inspection.conditions()[0].forced, expected);
        assert_eq!(inspection.conditions()[0].text, text);
    }

    let game = game.borrow();
    assert_eq!(game.commands.len(), 3);
    let BehaviorCommand::ForceCondition {
        entity,
        instance,
        leaf,
        value,
        ..
    } = &game.commands[0];
    assert_eq!(entity, ENTITY);
    assert_eq!(*instance, 5);
    assert_eq!(*leaf, 3);
    assert_eq!(*value, Some(true));
}

#[test]
fn a_refused_force_says_why_and_changes_nothing() {
    let game = Game::playing(Vec::new(), None);
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();
    game.borrow_mut().command_refusal = Some("the graph was replaced".to_owned());

    inspection.toggle_condition(0, &routes(&game)).unwrap();

    assert_eq!(inspection.notice(), "the graph was replaced");
    assert_eq!(inspection.conditions()[0].forced, None);
}

#[test]
fn more_than_the_document_holds_says_how_many_are_left_out() {
    let source = document();
    let records = (0..5)
        .map(|sequence| identified(&history(sequence), &source))
        .collect();
    let game = Game::playing(records, None);
    let mut inspection = BehaviorInspection::default();
    inspection.refresh(&routes(&game)).unwrap();

    let mut lines = Vec::new();
    section(&mut lines, "history", 3, inspection.history());

    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].0, "history-0");
    assert_eq!(lines[2].1, "and 3 more");
}
