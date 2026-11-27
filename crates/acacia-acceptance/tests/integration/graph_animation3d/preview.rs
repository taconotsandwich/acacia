//! A Playback Channel's states authored through the graph panel, then played from
//! the preview panel's buttons against the artifact the build imported.

use acacia_animation3d_editor::pose_preview::PoseGraphPreviewView;
use acacia_animation3d_editor::retarget_authoring::{AnimationClip3D, Skeleton};
use acacia_animation3d_editor::session::PosePreviewing;
use acacia_api_desc::DescriptorKey;
use acacia_core::{Asset, AssetId};
use acacia_graph_editor::graph_authoring::GraphImportState;
use acacia_graph_editor::session::GraphEditing;

use crate::rig;

use super::*;

pub(super) fn view(thread: &SessionThread) -> PoseGraphPreviewView {
    thread
        .handle()
        .with_session(|session| session.pose_preview_snapshot().unwrap())
        .unwrap()
}

/// The rig with a second animation, which moves the same joint through a span of
/// its own, so the pose says which clip sampled it. A clip samples only on the
/// skeleton it was imported for, so both have to come from one source.
fn write_two_clip_rig(directory: &std::path::Path) -> std::path::PathBuf {
    let path = rig::write_rig(directory, "rig", 1.0);
    let mut gltf: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let span: Vec<u8> = [0.0f32, 5.0, 0.0, 0.0, 6.0, 0.0]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    std::fs::write(directory.join("far.bin"), &span).unwrap();
    let count = |gltf: &serde_json::Value, list: &str| gltf[list].as_array().unwrap().len();
    let (buffer, view, accessor) = (
        count(&gltf, "buffers"),
        count(&gltf, "bufferViews"),
        count(&gltf, "accessors"),
    );
    let mut far = gltf["animations"][0].clone();
    far["name"] = serde_json::json!("far");
    far["samplers"][0]["output"] = serde_json::json!(accessor);
    let mut push = |list: &str, value: serde_json::Value| {
        gltf[list].as_array_mut().unwrap().push(value);
    };
    push(
        "buffers",
        serde_json::json!({"uri": "far.bin", "byteLength": span.len()}),
    );
    push(
        "bufferViews",
        serde_json::json!({"buffer": buffer, "byteOffset": 0, "byteLength": span.len()}),
    );
    push(
        "accessors",
        serde_json::json!({"bufferView": view, "componentType": 5126, "count": 2, "type": "VEC3"}),
    );
    push("animations", far);
    std::fs::write(&path, serde_json::to_vec_pretty(&gltf).unwrap()).unwrap();
    path
}

/// The height of the rig's second bone.
pub(super) fn joint_height(thread: &SessionThread) -> f32 {
    view(thread).frame.unwrap().model_matrices[1][13]
}

pub(super) fn advance(app: &mut App, thread: &SessionThread, seconds: f32) {
    thread
        .handle()
        .with_session(move |session| session.advance_pose_preview(seconds))
        .unwrap();
    run_until_idle(app);
}

fn press(app: &mut App, entity: acacia_core::Entity, row: &str, button: &str) {
    let at = center(
        app,
        entity,
        item(app, entity, "pose-preview-states", row, button),
    );
    click_at(app, at);
}

pub(super) fn press_panel(app: &mut App, entity: acacia_core::Entity, button: &str) {
    let at = center(app, entity, element(app, entity, button));
    click_at(app, at);
}

pub(super) fn port(node: &GraphNode, key: &str) -> String {
    node.ports
        .iter()
        .find(|port| port.definition.key.as_str() == key)
        .unwrap()
        .id
        .to_string()
}

/// A clip node set well away from where the channel's fields are pressed.
pub(super) fn clip_node(thread: &SessionThread, clip: AssetId, y: f32) -> GraphNode {
    let id = thread
        .handle()
        .with_session(move |session| {
            let (result, outcome) =
                session
                    .graphs_mut()
                    .create_graph_node(Keys::NODE_PLAY_CLIP, -900.0, y);
            assert!(result.is_success(), "{}", result.message);
            let id = outcome
                .unwrap()
                .created
                .into_iter()
                .find_map(|element| match element {
                    GraphElementId::Node(id) => Some(id),
                    _ => None,
                })
                .unwrap();
            let (result, _) = session.graphs_mut().set_graph_node_property_by_text(
                &id.to_string(),
                Keys::PROPERTY_CLIP,
                &clip.to_string(),
            );
            assert!(result.is_success(), "{}", result.message);
            id
        })
        .unwrap();
    document(thread).node(id).unwrap().clone()
}

/// The two-clip rig imported into the project, its skeleton set on the graph, and
/// its near and far clips.
pub(super) fn import_two_clip_rig(
    temp: &tempfile::TempDir,
    thread: &SessionThread,
) -> (AssetId, AssetId) {
    let assets = temp.path().join("graph").join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let (skeleton, near, far) = thread
        .handle()
        .with_session(move |session| {
            let service = session.project_import_service().unwrap();
            let outcome = service.import_file(&write_two_clip_rig(&assets)).unwrap();
            let id_of = |type_name: &str, subasset: Option<&str>| {
                outcome
                    .artifacts
                    .iter()
                    .find(|artifact| {
                        artifact.type_name == type_name
                            && (subasset.is_none() || artifact.subasset.as_deref() == subasset)
                    })
                    .unwrap()
                    .asset_id
            };
            (
                id_of(Skeleton::TYPE_NAME, None),
                id_of(AnimationClip3D::TYPE_NAME, Some("animation/0.acaciadata")),
                id_of(AnimationClip3D::TYPE_NAME, Some("animation/1.acaciadata")),
            )
        })
        .unwrap();
    thread
        .handle()
        .with_session(move |session| {
            let (result, _) = session.graphs_mut().set_graph_setting_by_text(
                Keys::PROPERTY_SKELETON,
                None,
                &skeleton.to_string(),
            );
            assert!(result.is_success(), "{}", result.message);
        })
        .unwrap();
    (near, far)
}

#[test]
fn a_playback_channel_plays_its_states_from_the_preview_panel() {
    let (temp, mut app, thread, entity, _source) =
        fixture_packages(&["acacia-graph", "acacia-animation3d", "acacia-import-gltf"]);
    let (near, far) = import_two_clip_rig(&temp, &thread);
    let near_node = clip_node(&thread, near, 0.0);
    let far_node = clip_node(&thread, far, 200.0);
    let channel = created(&mut app, &thread, Keys::NODE_PLAYBACK_CHANNEL);
    let list = property_key(channel.id, Keys::PROPERTY_STATES);
    for _ in 0..2 {
        let add = center(
            &app,
            entity,
            item(&app, entity, "graph-items", &list, "graph-list-add"),
        );
        click_at(&mut app, add);
    }
    let held = match held_value(&thread, channel.id, Keys::PROPERTY_STATES) {
        Some(GraphValue::List(list)) => list.values,
        held => panic!("{held:?}"),
    };
    assert_eq!(held.len(), 2);

    // The entries' fields run past the canvas's fold until the view pans to them.
    thread
        .handle()
        .with_session(|session| {
            let view = session.graphs().graph_snapshot().unwrap().view;
            session
                .graphs_mut()
                .set_graph_viewport([view.pan[0], view.pan[1] - 300.0], view.zoom)
        })
        .unwrap();
    run_until_idle(&mut app);
    let row = |index: usize, field: &str| format!("{list}\n{index}\n{field}");
    let field = |app: &App, index: usize, name: &str| {
        center(
            app,
            entity,
            item(
                app,
                entity,
                "graph-items",
                &row(index, name),
                "graph-property-value",
            ),
        )
    };
    for (index, name, tags) in [(0, "near", "calm, slow"), (1, "far", "")] {
        let at = field(&app, index, "name");
        commit_text(&mut app, at, name);
        if !tags.is_empty() {
            let at = field(&app, index, "tags");
            commit_text(&mut app, at, tags);
        }
    }
    let GraphValue::Map(first) = &match held_value(&thread, channel.id, Keys::PROPERTY_STATES) {
        Some(GraphValue::List(list)) => list.values,
        held => panic!("{held:?}"),
    }[0]
    .clone() else {
        panic!("a state entry holds its fields");
    };
    assert_eq!(first.values["name"], GraphValue::String("near".into()));
    assert_eq!(
        row_text(&app, entity, "graph-items", &row(0, "tags"), "value"),
        "calm, slow"
    );

    // An edge per entry, in entry order, and the channel on the output.
    let output = document(&thread)
        .nodes
        .iter()
        .find(|node| node.kind.key.as_str() == Keys::NODE_OUTPUT)
        .unwrap()
        .clone();
    let old_edge = document(&thread).edges[0].id.to_string();
    let states = port(&channel, Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE);
    let wires = [
        (port(&near_node, Keys::PORT_PLAY_CLIP_POSE), states.clone()),
        (port(&far_node, Keys::PORT_PLAY_CLIP_POSE), states),
        (
            port(&channel, Keys::PORT_PLAYBACK_CHANNEL_POSE),
            port(&output, Keys::PORT_OUTPUT_INPUT),
        ),
    ];
    thread
        .handle()
        .with_session(move |session| {
            let (result, _) = session.graphs_mut().disconnect_graph_edge(&old_edge);
            assert!(result.is_success(), "{}", result.message);
            for (from, to) in &wires {
                let (result, _) = session.graphs_mut().connect_graph_ports(from, to);
                assert!(result.is_success(), "{}", result.message);
            }
        })
        .unwrap();
    run_until_idle(&mut app);
    let import_state = |thread: &SessionThread| {
        thread
            .handle()
            .with_session(|session| session.graphs().graph_snapshot().unwrap().import_state)
            .unwrap()
    };
    assert_eq!(import_state(&thread), GraphImportState::Imported);

    // The panel offers a preview only for what can be previewed, and runs the
    // build's artifact once asked.
    show(&mut app, "assets", "animation");
    press_panel(&mut app, entity, "pose-preview-open");
    let opened = view(&thread);
    assert!(opened.frame.is_some(), "{}", opened.status);
    let [offered] = opened.channels.as_slice() else {
        panic!("{:?}", opened.channels);
    };
    assert_eq!(offered.source_node, Some(channel.id.uuid()));
    let names: Vec<_> = offered
        .states
        .iter()
        .map(|state| state.name.as_str())
        .collect();
    assert_eq!(names, ["near", "far"]);
    assert_eq!(offered.states[0].tags, ["calm", "slow"]);
    assert_eq!(offered.states[0].source_node, Some(near_node.id.uuid()));
    assert_eq!(offered.states[1].source_node, Some(far_node.id.uuid()));
    let near_row = format!("{}:0", offered.id);
    let far_row = format!("{}:1", offered.id);
    assert!(!offered.can_follow, "nothing played yet");

    // Play moves the bone through the state's clip.
    press(&mut app, entity, &far_row, "pose-preview-play");
    advance(&mut app, &thread, 0.5);
    let playing = view(&thread);
    assert_eq!(playing.channels[0].shown, Some(1), "{}", playing.status);
    assert!(playing.channels[0].can_follow);
    let height = joint_height(&thread);
    assert!(
        (5.0..=6.0).contains(&height),
        "far clip reaches 5 to 6, at {height}"
    );
    assert!(
        row_text(&app, entity, "pose-preview-states", &far_row, "label").contains("(showing)"),
        "the row says which state shows"
    );

    // Then waits for the clip to end and follows it.
    press(&mut app, entity, &near_row, "pose-preview-then");
    assert_eq!(
        view(&thread).channels[0].shown,
        Some(1),
        "it waits for the clip"
    );
    advance(&mut app, &thread, 1.0);
    advance(&mut app, &thread, 0.25);
    assert_eq!(view(&thread).channels[0].shown, Some(0));
    let height = joint_height(&thread);
    assert!(
        (1.0..=2.0).contains(&height),
        "near clip reaches 1 to 2, at {height}"
    );

    // Time alone moves a running preview.
    assert!(
        app.world
            .resource::<acacia_app::FrameDemand>()
            .time_until_timed_frame()
            .is_some(),
        "the panel asks for the frame that moves it"
    );
    let revision = view(&thread).revision;
    wait(&mut app, 0.06);
    assert!(
        view(&thread).revision > revision,
        "the panel's tick evaluates it"
    );

    // Reveal goes from what shows to the authored node responsible for it.
    press(&mut app, entity, &far_row, "pose-preview-reveal");
    let selected = thread
        .handle()
        .with_session(|session| session.graphs().graph_snapshot().unwrap().view.primary)
        .unwrap();
    assert_eq!(selected, Some(GraphElementId::Node(far_node.id)));

    // A successful build replaces what runs.
    let channel_id = channel.id.to_string();
    let rename = channel_id.clone();
    thread
        .handle()
        .with_session(move |session| {
            let (result, _) = session.graphs_mut().set_graph_node_list_element_by_text(
                &rename,
                Keys::PROPERTY_STATES,
                1,
                &["name"],
                None,
                "distant",
            );
            assert!(result.is_success(), "{}", result.message);
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(view(&thread).channels[0].states[1].name, "distant");

    // A failed one says why and leaves the last usable artifact running.
    let far_edge = document(&thread)
        .edges
        .iter()
        .find(|edge| edge.from.node == far_node.id)
        .unwrap()
        .id
        .to_string();
    thread
        .handle()
        .with_session(move |session| {
            let (result, _) = session.graphs_mut().disconnect_graph_edge(&far_edge);
            assert!(result.is_success(), "{}", result.message);
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(
        matches!(import_state(&thread), GraphImportState::Failed(_)),
        "{:?}",
        import_state(&thread)
    );
    let footer = text_of(&app, entity, element(&app, entity, "graph-status"));
    assert!(footer.contains("animation3d.state_pose_count"), "{footer}");
    let kept = view(&thread);
    assert_eq!(kept.channels[0].states.len(), 2, "{}", kept.status);
    press(&mut app, entity, &far_row, "pose-preview-play");
    advance(&mut app, &thread, 0.5);
    assert_eq!(view(&thread).channels[0].shown, Some(1));

    press_panel(&mut app, entity, "pose-preview-close");
    assert!(
        thread
            .handle()
            .with_session(|session| session.pose_preview_snapshot().is_none())
            .unwrap()
    );
    assert!(!has_item(
        &app,
        entity,
        "pose-preview-states",
        &far_row,
        "pose-preview-play"
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Six states do not fit the panel at its shortest, so they scroll inside it and
/// the panel's own toolbar stays reachable.
#[test]
fn a_long_state_list_scrolls_above_the_toolbar_of_the_shortest_panel() {
    let (temp, mut app, thread, entity, _source) =
        fixture_packages(&["acacia-graph", "acacia-animation3d", "acacia-import-gltf"]);
    let (near, _) = import_two_clip_rig(&temp, &thread);
    let clips: Vec<_> = (0..6)
        .map(|index| clip_node(&thread, near, index as f32 * 200.0))
        .collect();
    let channel = created(&mut app, &thread, Keys::NODE_PLAYBACK_CHANNEL);
    let list = property_key(channel.id, Keys::PROPERTY_STATES);
    let add = center(
        &app,
        entity,
        item(&app, entity, "graph-items", &list, "graph-list-add"),
    );
    click_at(&mut app, add);
    let Some(GraphValue::List(mut states)) = held_value(&thread, channel.id, Keys::PROPERTY_STATES)
    else {
        panic!("a Playback Channel holds a list of states");
    };
    let GraphValue::Map(entry) = states.values[0].clone() else {
        panic!("a state entry holds its fields");
    };
    states.values = (0..6)
        .map(|index| {
            let mut state = entry.clone();
            state
                .values
                .insert("name".into(), GraphValue::String(format!("state {index}")));
            GraphValue::Map(state)
        })
        .collect();

    let graph = document(&thread);
    let old_edge = graph.edges[0].id.to_string();
    let output = graph
        .nodes
        .iter()
        .find(|node| node.kind.key.as_str() == Keys::NODE_OUTPUT)
        .unwrap();
    let input = port(&channel, Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE);
    let mut wires: Vec<_> = clips
        .iter()
        .map(|clip| (port(clip, Keys::PORT_PLAY_CLIP_POSE), input.clone()))
        .collect();
    wires.push((
        port(&channel, Keys::PORT_PLAYBACK_CHANNEL_POSE),
        port(output, Keys::PORT_OUTPUT_INPUT),
    ));
    let node = channel.id;
    thread
        .handle()
        .with_session(move |session| {
            let (result, _) = session.graphs_mut().set_graph_node_property(
                node,
                DescriptorKey::new(Keys::PROPERTY_STATES).unwrap(),
                Some(GraphValue::List(states)),
            );
            assert!(result.is_success(), "{}", result.message);
            let (result, _) = session.graphs_mut().disconnect_graph_edge(&old_edge);
            assert!(result.is_success(), "{}", result.message);
            for (from, to) in &wires {
                let (result, _) = session.graphs_mut().connect_graph_ports(from, to);
                assert!(result.is_success(), "{}", result.message);
            }
        })
        .unwrap();
    run_until_idle(&mut app);

    show(&mut app, "assets", "animation");
    press_panel(&mut app, entity, "pose-preview-open");
    let opened = view(&thread);
    assert_eq!(opened.channels[0].states.len(), 6, "{}", opened.status);
    let of = |id: &str| rect(&app, entity, element(&app, entity, id));
    let bottom = |id: &str| of(id)[1] + of(id)[3];
    assert!(
        of("animation-panel")[3] <= 184.0,
        "this is the panel at its shortest"
    );
    let panel = bottom("animation-panel");
    assert!(bottom("pose-preview-panel") <= panel);
    assert!(bottom("pose-preview-close") <= panel);
    assert!(
        bottom("animation-new") <= panel,
        "the toolbar stays in the panel"
    );
    assert!(
        of("pose-preview-states")[3] > of("pose-preview-panel")[3],
        "the states run past what the preview shows, and scroll"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A graph with no skeleton has nothing to pose, and the panel says what to do.
#[test]
fn a_graph_without_a_skeleton_says_what_its_preview_needs() {
    let (_temp, mut app, thread, entity, _source) = fixture();
    thread
        .handle()
        .with_session(|session| {
            let (result, _) = session.graphs_mut().create_graph_variable(Keys::TYPE_FLOAT);
            assert!(result.is_success(), "{}", result.message);
        })
        .unwrap();
    run_until_idle(&mut app);
    show(&mut app, "assets", "animation");
    press_panel(&mut app, entity, "pose-preview-open");
    let opened = view(&thread);
    assert_eq!(opened.status, "Set this graph's skeleton to preview it.");
    assert!(opened.frame.is_none());
    let status = text_of(&app, entity, element(&app, entity, "pose-preview-status"));
    assert_eq!(status, "Set this graph's skeleton to preview it.");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
