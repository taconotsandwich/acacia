//! The inspector's reading and deciding, over routes answered here. The window it draws on opens
//! through the editor host's tests, and its answers come from a real session in theirs.

use std::cell::RefCell;

use acacia_animation3d::graph::descriptor::AnimationParameterKind;
use acacia_animation3d::inspection::{
    ActiveNode, AnimationEntryTarget, AnimatorBlending, AnimatorInspection, AnimatorPoseGraph, ChannelInspection,
    ClipContribution, MontageContribution, OutgoingContribution, ParameterInspection, TransitionInspection,
};
use acacia_core::__private::playback::handle_from_raw;
use acacia_core::AssetId;
use acacia_core::playback::{
    PlaybackContribution, PlaybackHistoryEntry, PlaybackHistoryEvent, PlaybackOwner, PlaybackPhase, PlaybackResult,
    PlaybackRow,
};
use acacia_editor_rs::__private::EDITOR_PACKAGE_ASSETS;
use acacia_editor_rs::{Value, json};
use acacia_ui_core::UINodeDocument;
use acacia_ui_core::node_document::UINodeKind;

use super::AnimationInspector;
use super::model::{AnimationInspection, EntrySelection, short};
use acacia_graph_editor::inspector_lines::{InspectorRouteError, InspectorWindowCore};

const ANIMATOR: &str = "22222222-2222-4222-8222-222222222222";
const SPRITE: &str = "55555555-5555-4555-8555-555555555555";
const PLAY: &str = "play:11111111-1111-4111-8111-111111111111";
const REVISION: u64 = u64::MAX - 7;

struct Assets {
    graph: AssetId,
    clip: AssetId,
    montage: AssetId,
    outgoing: AssetId,
    sprite_clip: AssetId,
}

impl Assets {
    fn new() -> Self {
        Self {
            graph: AssetId::new(),
            clip: AssetId::new(),
            montage: AssetId::new(),
            outgoing: AssetId::new(),
            sprite_clip: AssetId::new(),
        }
    }
}

fn playback(asset: AssetId, source_node: Option<u32>) -> PlaybackRow {
    PlaybackRow {
        handle: handle_from_raw(3),
        owner: acacia_core::engine::playback_owner_from_raw(9),
        asset: Some(asset),
        source_node,
        time: Some(0.5),
        progress: Some(0.25),
        phase: PlaybackPhase::Playing,
        result: PlaybackResult::Active,
        contribution: PlaybackContribution::Active,
    }
}

fn animator(assets: &Assets) -> AnimatorInspection {
    AnimatorInspection {
        graph: assets.graph,
        graph_revision: Some(REVISION),
        playbacks: vec![playback(assets.clip, Some(7))],
        blending: AnimatorBlending {
            clips: vec![ClipContribution {
                clip: assets.clip,
                time: 0.5,
                weight: 0.75,
            }],
            montages: vec![MontageContribution {
                slot: "upper".to_owned(),
                handle: handle_from_raw(4),
                montage: assets.montage,
                weight: 0.5,
            }],
            outgoing: vec![OutgoingContribution {
                handle: handle_from_raw(2),
                asset: Some(assets.outgoing),
                weight: None,
            }],
            transitions: vec![TransitionInspection {
                channel: 5,
                source_node: Some(11),
                from_state: 0,
                from: "Idle".to_owned(),
                to_state: 1,
                to: "Jump".to_owned(),
                progress: 0.4,
                from_frozen_pose: true,
                interrupted: true,
            }],
        },
        pose_graph: AnimatorPoseGraph {
            active_nodes: vec![ActiveNode {
                source_node: 7,
                kind: "clip".to_owned(),
            }],
            channels: vec![ChannelInspection {
                channel: 5,
                source_node: Some(11),
                state: 0,
                state_name: "Idle".to_owned(),
                states: vec!["Idle".to_owned(), "Jump".to_owned()],
                normalized_time: Some(0.5),
            }],
            parameters: vec![ParameterInspection {
                name: "mix".to_owned(),
                kind: AnimationParameterKind::Float,
                value: acacia_value::Value::from_f32(0.25),
            }],
            speed: 1.0,
            lod_level: 2,
        },
    }
}

fn history(assets: &Assets) -> Vec<PlaybackHistoryEntry> {
    let entity = ANIMATOR.parse().unwrap();
    let entry = |sequence, event| PlaybackHistoryEntry {
        sequence,
        frame: 10 + sequence,
        entity,
        event,
    };
    let handle = handle_from_raw(3);
    vec![
        entry(
            0,
            PlaybackHistoryEvent::Started {
                handle,
                owner: acacia_core::engine::playback_owner_from_raw(9),
                asset: Some(assets.clip),
            },
        ),
        entry(
            1,
            PlaybackHistoryEvent::TransitionStarted {
                channel: 5,
                from: "Idle".to_owned(),
                to: "Jump".to_owned(),
            },
        ),
        entry(
            2,
            PlaybackHistoryEvent::TransitionInterrupted {
                channel: 5,
                from: "Jump".to_owned(),
                to: "Idle".to_owned(),
            },
        ),
        entry(
            3,
            PlaybackHistoryEvent::TransitionFinished {
                channel: 5,
                state: "Idle".to_owned(),
            },
        ),
        entry(
            4,
            PlaybackHistoryEvent::Ended {
                handle,
                result: PlaybackResult::Cancelled,
            },
        ),
        entry(5, PlaybackHistoryEvent::TornDown),
    ]
}

/// The whole of what a running session answers, as the route says it.
fn reading(source: &str, previewing: bool, assets: &Assets) -> Value {
    json!({
        "status": "ok",
        "source": source,
        "previewing": previewing,
        "frame": 12,
        "animators": [{ "entity": ANIMATOR, "inspection": animator(assets) }],
        "sprites": [{ "entity": SPRITE, "playbacks": [playback(assets.sprite_clip, None)] }],
        "history": history(assets),
    })
}

struct Editor {
    inspect: Value,
    reveal: Value,
    command: Value,
    asked: Vec<(String, Value)>,
}

impl Editor {
    fn answering(inspect: Value) -> RefCell<Self> {
        RefCell::new(Self {
            inspect,
            reveal: json!({ "status": "ok" }),
            command: json!({ "status": "ok" }),
            asked: Vec::new(),
        })
    }
}

fn routes(cell: &RefCell<Editor>) -> impl Fn(&str, Value) -> Result<Value, InspectorRouteError> + '_ {
    move |route, arguments| {
        let mut editor = cell.borrow_mut();
        let name = route.rsplit('.').next().unwrap().to_owned();
        let answer = match name.as_str() {
            "Inspect" => editor.inspect.clone(),
            "RevealEntry" => editor.reveal.clone(),
            _ => editor.command.clone(),
        };
        editor.asked.push((name, arguments));
        Ok(answer)
    }
}

fn read(cell: &RefCell<Editor>) -> AnimationInspection {
    let mut inspection = AnimationInspection::default();
    inspection.refresh(&routes(cell)).unwrap();
    inspection
}

fn texts(rows: &[super::model::AnimationRow]) -> Vec<&str> {
    rows.iter().map(|row| row.text.as_str()).collect()
}

#[test]
fn every_column_of_a_reading_reaches_a_line() {
    let assets = Assets::new();
    let editor = Editor::answering(reading(PLAY, false, &assets));
    let inspection = read(&editor);
    let entity = short(ANIMATOR);
    let sprite = short(SPRITE);
    let clip = short(&assets.clip.to_string());

    assert_eq!(inspection.status(), "Playing, frame 12");
    assert_eq!(
        texts(inspection.playback()),
        [
            format!("{entity} handle 3, owner 9, {clip}: 0.50s, 25%, Playing, Active"),
            format!(
                "{sprite} handle 3, owner 9, {}: 0.50s, 25%, Playing, Active",
                short(&assets.sprite_clip.to_string())
            ),
        ]
    );
    assert_eq!(
        texts(inspection.blending()),
        [
            format!("{entity} clip {clip}: weight 0.75 at 0.50s"),
            format!(
                "{entity} montage {} on upper, handle 4: weight 0.50",
                short(&assets.montage.to_string())
            ),
            format!(
                "{entity} outgoing handle 2, {}: weight shared",
                short(&assets.outgoing.to_string())
            ),
            format!("{entity} channel 5: Idle to Jump 40%, cut in, from a held pose"),
        ]
    );
    assert_eq!(
        texts(inspection.pose_graph()),
        [
            format!("{entity} speed 1.00, LOD 2"),
            format!("{entity} node 7: clip"),
            format!("{entity} channel 5: Idle at 0.50"),
            format!("{entity} mix = 0.25"),
        ]
    );
    assert_eq!(
        texts(inspection.history()),
        [
            format!("15 {entity} torn down"),
            format!("14 {entity} ended handle 3: Cancelled"),
            format!("13 {entity} channel 5: now Idle"),
            format!("12 {entity} channel 5: Jump to Idle cut short"),
            format!("11 {entity} channel 5: Idle to Jump"),
            format!("10 {entity} started handle 3, owner 9, {clip}"),
        ],
        "newest first"
    );
}

#[test]
fn a_row_leads_to_its_node_while_it_has_one_and_else_to_its_asset() {
    let assets = Assets::new();
    let editor = Editor::answering(reading(PLAY, false, &assets));
    let inspection = read(&editor);
    let node = |node| {
        Some(AnimationEntryTarget::Node {
            graph: assets.graph,
            revision: REVISION,
            node,
        })
    };
    let asset = |asset| Some(AnimationEntryTarget::Asset(asset));
    let targets = |rows: &[super::model::AnimationRow]| -> Vec<_> { rows.iter().map(|row| row.target()).collect() };

    assert_eq!(targets(inspection.playback()), [node(7), asset(assets.sprite_clip)]);
    assert_eq!(
        targets(inspection.blending()),
        [
            asset(assets.clip),
            asset(assets.montage),
            asset(assets.outgoing),
            node(11)
        ]
    );
    assert_eq!(targets(inspection.pose_graph()), [None, node(7), node(11), None]);
    assert_eq!(
        targets(inspection.history()),
        [
            None,
            asset(assets.clip),
            node(11),
            node(11),
            node(11),
            asset(assets.clip)
        ],
        "an end leads where its start did, and a transition to its channel"
    );
}

#[test]
fn a_graph_that_has_not_run_gives_a_row_its_asset() {
    let assets = Assets::new();
    let mut unrun = animator(&assets);
    unrun.graph_revision = None;
    let editor = Editor::answering(json!({
        "status": "ok",
        "source": PLAY,
        "frame": 0,
        "animators": [{ "entity": ANIMATOR, "inspection": unrun }],
        "sprites": [],
        "history": [],
    }));
    let inspection = read(&editor);

    assert_eq!(
        inspection.playback()[0].target(),
        Some(AnimationEntryTarget::Asset(assets.clip))
    );
    assert_eq!(inspection.pose_graph()[1].target(), None);
}

#[test]
fn selecting_a_row_asks_for_where_it_leads_as_of_its_source() {
    let assets = Assets::new();
    let editor = Editor::answering(reading(PLAY, false, &assets));
    let mut inspection = read(&editor);
    inspection.report("an earlier problem".to_owned());
    let row = inspection.playback()[0].clone();

    assert_eq!(
        inspection.select(&row, &routes(&editor)).unwrap(),
        EntrySelection::Shown
    );

    assert_eq!(inspection.notice(), "");
    let (route, arguments) = editor.borrow().asked.last().cloned().unwrap();
    assert_eq!(route, "RevealEntry");
    assert_eq!(arguments["source"], PLAY);
    assert_eq!(
        serde_json::from_value::<AnimationEntryTarget>(arguments["target"].clone()).unwrap(),
        AnimationEntryTarget::Node {
            graph: assets.graph,
            revision: REVISION,
            node: 7
        },
        "the revision survives the trip whole"
    );
}

#[test]
fn a_refused_row_says_why_in_the_words_of_the_panel() {
    let assets = Assets::new();
    let editor = Editor::answering(reading(PLAY, false, &assets));
    let mut inspection = read(&editor);
    let row = inspection.playback()[0].clone();

    for (reason, selection, notice) in [
        (
            "stale_session",
            EntrySelection::OldSession,
            "This entry is from a session that has ended.",
        ),
        (
            "stale_graph",
            EntrySelection::OldRevision,
            "This entry is from an older revision of its graph. Run it again to see the current one.",
        ),
        (
            "node_not_authored",
            EntrySelection::NoNode,
            "No node of the authored graph became this entry.",
        ),
        ("selection", EntrySelection::Refused, "what the editor said"),
    ] {
        editor.borrow_mut().reveal = json!({ "status": "refused", "reason": reason, "detail": "what the editor said" });
        assert_eq!(inspection.select(&row, &routes(&editor)).unwrap(), selection);
        assert_eq!(inspection.notice(), notice);
    }
}

#[test]
fn a_row_with_nowhere_to_lead_asks_nothing() {
    let assets = Assets::new();
    let editor = Editor::answering(reading(PLAY, false, &assets));
    let mut inspection = read(&editor);
    let row = inspection.pose_graph()[0].clone();
    let asked = editor.borrow().asked.len();

    assert_eq!(
        inspection.select(&row, &routes(&editor)).unwrap(),
        EntrySelection::NoTarget
    );

    assert_eq!(editor.borrow().asked.len(), asked);
    assert_eq!(inspection.notice(), "This entry has nothing authored to show.");
}

#[test]
fn only_a_preview_offers_its_states_to_play() {
    let assets = Assets::new();
    let editor = Editor::answering(reading("preview:4", true, &assets));
    let mut inspection = read(&editor);

    assert_eq!(inspection.status(), "Previewing, frame 12");
    let states: Vec<_> = inspection
        .preview_states()
        .iter()
        .map(|state| state.text.as_str())
        .collect();
    assert_eq!(states, ["Play Idle", "Play Jump"]);

    inspection.play_preview_state(1, &routes(&editor)).unwrap();
    {
        let editor = editor.borrow();
        let (route, arguments) = editor
            .asked
            .iter()
            .find(|(route, _)| route == "PlayPreviewState")
            .unwrap();
        assert_eq!(route, "PlayPreviewState");
        assert_eq!(arguments["channel"], 5);
        assert_eq!(arguments["state"], 1);
        assert_eq!(arguments["fade"], 0.25);
    }

    let asked = editor.borrow().asked.len();
    inspection.play_preview_state(2, &routes(&editor)).unwrap();
    assert_eq!(editor.borrow().asked.len(), asked, "no such state");

    let playing = Editor::answering(reading(PLAY, false, &assets));
    assert!(read(&playing).preview_states().is_empty());
}

#[test]
fn interrupting_asks_for_it_and_reads_how_it_ended() {
    let assets = Assets::new();
    let editor = Editor::answering(reading("preview:4", true, &assets));
    let mut inspection = read(&editor);
    let asked = editor.borrow().asked.len();

    inspection.interrupt_preview(&routes(&editor)).unwrap();

    let editor = editor.borrow();
    let asked: Vec<_> = editor.asked[asked..].iter().map(|(route, _)| route.as_str()).collect();
    assert_eq!(asked, ["InterruptPreview", "Inspect"]);
}

#[test]
fn a_refused_command_says_why_and_outlasts_the_reading_after_it() {
    let editor = Editor::answering(json!({ "status": "none" }));
    editor.borrow_mut().command = json!({
        "status": "refused",
        "reason": "no_graph_open",
        "detail": "no Graph asset is open to preview",
    });
    let mut inspection = read(&editor);

    inspection.open_preview(&routes(&editor)).unwrap();

    assert_eq!(inspection.notice(), "no Graph asset is open to preview");
    inspection.refresh(&routes(&editor)).unwrap();
    assert_eq!(
        inspection.notice(),
        "no Graph asset is open to preview",
        "the next refresh must not wipe it before it is read"
    );
}

#[test]
fn what_an_earlier_source_showed_goes_with_it() {
    let assets = Assets::new();
    let editor = Editor::answering(reading(PLAY, false, &assets));
    let mut inspection = read(&editor);
    inspection.report("about that session".to_owned());

    editor.borrow_mut().inspect = json!({ "status": "none" });
    inspection.refresh(&routes(&editor)).unwrap();

    assert_eq!(
        inspection.status(),
        "Nothing is running. Enter Play, preview the open graph, or show a sprite clip."
    );
    assert_eq!(inspection.notice(), "");
    assert!(inspection.playback().is_empty());
    assert!(inspection.blending().is_empty());
    assert!(inspection.pose_graph().is_empty());
    assert!(inspection.history().is_empty());

    editor.borrow_mut().inspect = reading(PLAY, false, &assets);
    inspection.refresh(&routes(&editor)).unwrap();
    inspection.report("about this session".to_owned());
    editor.borrow_mut().inspect = reading("preview:4", true, &assets);
    inspection.refresh(&routes(&editor)).unwrap();
    assert_eq!(inspection.notice(), "", "another source, another notice");
}

#[test]
fn a_reading_it_cannot_take_says_why_and_shows_no_rows() {
    let assets = Assets::new();
    let editor = Editor::answering(reading(PLAY, false, &assets));
    let mut inspection = read(&editor);

    editor.borrow_mut().inspect = json!({
        "status": "refused",
        "reason": "stale_graph",
        "detail": "the graph moved on",
    });
    inspection.refresh(&routes(&editor)).unwrap();

    assert_eq!(inspection.status(), "the graph moved on");
    assert!(inspection.playback().is_empty());
}

#[test]
fn the_document_holds_a_line_for_every_line_the_window_draws() {
    let assets = Assets::new();
    let editor = Editor::answering(reading("preview:4", true, &assets));
    let window = AnimationInspector {
        core: InspectorWindowCore::new(read(&editor)),
    };
    let embedded = EDITOR_PACKAGE_ASSETS
        .iter()
        .find(|asset| asset.package == "acacia-animation3d" && asset.path == "animation-inspector.html")
        .expect("the package embeds the window's document");
    let (_asset, document) = UINodeDocument::from_node_bytes(embedded.bytes).unwrap();

    let ids = document
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            UINodeKind::Element(element) => element.dom_id.as_deref(),
            UINodeKind::Text(_) => None,
        })
        .collect::<Vec<_>>();

    let lines = AnimationInspector::lines(&window.core.inspection);
    for (element, _) in &lines {
        assert!(ids.contains(&element.as_str()), "{element} is not in the document");
    }
    let shown = |element: &str| {
        lines
            .iter()
            .find(|(name, _)| name == element)
            .map(|(_, text)| text.as_str())
            .unwrap()
    };
    assert_eq!(shown("status"), "Previewing, frame 12");
    assert_eq!(shown("state-1"), "Play Jump");
    assert_eq!(shown("playback-0"), window.core.inspection.playback()[0].text);
    assert_eq!(shown("blending-3"), window.core.inspection.blending()[3].text);
    assert_eq!(shown("pose-1"), window.core.inspection.pose_graph()[1].text);
    assert_eq!(shown("history-0"), window.core.inspection.history()[0].text);
}
