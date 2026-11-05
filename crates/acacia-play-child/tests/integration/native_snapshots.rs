use std::path::Path;

use acacia_editor::presentation::{
    asset_structure::AssetStructurePanel, inspector::InspectorPanel,
};
use acacia_editor::session::{EditorSession, InspectorFieldEdit};
use acacia_editor::state::{EditorState, Node};
use acacia_editor_play::{PlayChild, PlayWorldView};

pub(super) fn member_fields_reach_the_live_inspector(project: &Path) {
    let mut source = acacia_node::parse_node_file(&super::WORLD.replace(
        "[node.scripts.\"script_first::Countdown\"]",
        "[node.scripts.\"script_first::Countdown\"]\nticks = 10",
    ))
    .unwrap();
    source.nodes.truncate(1);
    let mut root = source.nodes[0].clone();
    root.id = "22000000-0000-0000-0000-000000000001".parse().unwrap();
    root.name = "Source Root".into();
    root.scripts.clear();
    source.nodes[0].parent = Some(root.id);
    let child = source.nodes[0].id;
    source.nodes.insert(0, root.clone());
    let asset = "assets/nodes/native-snapshot.acacia";
    std::fs::create_dir_all(project.join("assets/nodes")).unwrap();
    let source_text = acacia_node::to_toml_string(&source).unwrap();
    std::fs::write(project.join(asset), &source_text).unwrap();
    root.id = "33000000-0000-0000-0000-000000000001".parse().unwrap();
    root.name = "Instance Root".into();
    root.instance = Some(asset.into());
    let root_id = root.id;
    let member = acacia_node::remap_descendant_id(root.id, child).to_string();
    let mut state = EditorState::default();
    state.set_project("Native Snapshot", project.to_str().unwrap(), "Ready");
    state.set_world_document("assets/worlds/native-snapshot.acacia", &source.header);
    state.set_nodes(vec![Node::from_node_data(
        root,
        source.header.format_version,
    )]);
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(PlayChild::new()).unwrap();
    assert!(session.enter_play_mode().unwrap().is_success());
    assert!(session.pause_play_mode().unwrap().is_success());
    assert!(session.select_node(&member).is_success());
    session.set_play_world_view(Some(PlayWorldView {
        inspect: Some(member.parse().unwrap()),
        ui_canvases: false,
    }));
    session.sync_play_world().unwrap();
    let snapshot = session.snapshot();
    let structure = AssetStructurePanel::from_snapshot(&snapshot);
    let panel = InspectorPanel::from_snapshot(&snapshot, &structure);
    let row = panel
        .rows
        .iter()
        .find(|row| {
            row.script && row.component == "script_first::Countdown" && row.field_key == "ticks"
        })
        .expect("active native fields must be visible on an instance member");
    assert!(row.editable);
    assert!(row.value.parse::<u32>().unwrap() >= 10);
    let edit = session.edit_inspector_field(&row.stamp, InspectorFieldEdit::Value("0"));
    assert!(edit.is_success(), "{edit:?}");
    session.step_play_mode(1).unwrap();
    session.step_play_mode(1).unwrap();
    assert!(
        !session
            .play_snapshot()
            .unwrap()
            .nodes
            .iter()
            .any(|node| node.id.to_string() == member)
    );
    let authored = session.to_node_file().unwrap();
    let root = authored
        .nodes
        .iter()
        .find(|node| node.id == root_id)
        .unwrap();
    assert!(root.scripts.is_empty());
    assert!(root.overrides.is_some());
    assert_eq!(
        std::fs::read_to_string(project.join(asset)).unwrap(),
        source_text
    );
    session.exit_play_mode().unwrap();
    drop(session);
}
