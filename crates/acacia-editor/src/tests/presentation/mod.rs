use super::*;
use crate::session::EditorSession;

#[test]
fn opening_reference_picker_resets_previous_search_and_folds() {
    let mut picker = ReferencePicker::default();
    picker.open("asset", "acacia.image.texture");
    picker.tree.filter = "wall".into();
    picker.tree.toggle("textures");
    picker.open("node", "");
    assert_eq!(picker.kind, "node");
    assert!(picker.asset_kind.is_empty());
    assert!(picker.tree.filter.is_empty());
    assert!(picker.tree.collapsed.is_empty());
}

#[test]
fn session_publishes_view_changes_without_creating_history() {
    let mut session = EditorSession::new();
    let before = session.snapshot();
    session.presentation_mut().hierarchy.toggle("parent");
    session.presentation_mut().hierarchy.filter = "camera".into();
    session.presentation_mut().profiler.select_frame(42);
    let snapshot = session.snapshot_handle().read().snapshot;
    assert!(snapshot.presentation.hierarchy.collapsed.contains("parent"));
    assert_eq!(snapshot.presentation.hierarchy.filter, "camera");
    assert_eq!(snapshot.presentation.profiler.selected, Some(42));
    assert!(!snapshot.presentation.profiler.follow_live);
    assert_eq!(snapshot.can_undo, before.can_undo);
    assert_eq!(snapshot.dirty_state, before.dirty_state);
}

use super::activity::*;
use super::assets::*;
use super::options::*;
use crate::asset_tree::FolderNode;
use crate::session::{EditorJobStatus, ScriptChangePolicy, ScriptReloadState};
use crate::state::{AssetEntry, ConsoleEntry, Node, ScriptBehaviorEntry};
use acacia_api_desc::ComponentCategory;

mod script_reference_options;

pub(in crate::presentation) fn node(
    id: &str,
    name: &str,
    parent: Option<&str>,
    order: i32,
) -> Node {
    Node::new(id, name)
        .with_parent_id(parent.map(str::to_string))
        .with_order(order)
}

pub(in crate::presentation) fn node_with_scripts(
    id: &str,
    name: &str,
    parent: Option<&str>,
    order: i32,
    scripts: &[&str],
) -> Node {
    let mut node = node(id, name, parent, order);
    for script in scripts {
        node.scripts.insert(
            (*script).to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
    }
    node
}

pub(in crate::presentation) fn ref_option_pairs(
    rows: &[ReferenceOptionRow],
) -> Vec<(String, String)> {
    rows.iter()
        .map(|row| (row.label.to_string(), row.value.to_string()))
        .collect()
}

pub(in crate::presentation) fn ref_option_tree(
    rows: &[ReferenceOptionRow],
) -> Vec<(String, String, i32, bool)> {
    rows.iter()
        .map(|row| {
            (
                row.label.to_string(),
                row.value.to_string(),
                row.depth,
                row.is_folder,
            )
        })
        .collect()
}

pub(in crate::presentation) fn no_collapsed() -> HashSet<String> {
    HashSet::new()
}

mod activity;
mod assets;
mod component_option_icons;
mod component_options;
mod declared_component_icons;
mod declared_hierarchy_icons;
mod reference_groups;
mod reference_options;

mod inspector;

mod game_view;
mod panels;
mod preview_providers;

mod selection;

#[test]
fn the_game_view_offers_a_free_size_and_the_players_window_size() {
    let player = GameViewSize::Player {
        width: 640,
        height: 360,
    };
    let sizes = GameViewSettings::sizes((640, 360));
    assert_eq!(sizes[..2], [GameViewSize::Free, player]);
    assert_eq!(
        GameViewSettings::default().size((640, 360)),
        Some(GameViewSize::Free)
    );
    let chosen = |profile_index| {
        let mut settings = GameViewSettings::default();
        settings.profile_index = profile_index;
        settings.size((640, 360))
    };
    assert_eq!(chosen(0), Some(GameViewSize::Free));
    assert_eq!(chosen(12), None);
    assert_eq!(chosen(-1), None);
    assert_eq!(
        sizes[..2]
            .iter()
            .copied()
            .map(GameViewSize::label)
            .collect::<Vec<_>>(),
        ["Free", "Player (640 x 360)"]
    );
    assert_eq!(
        sizes[..2]
            .iter()
            .copied()
            .map(GameViewSize::aspect)
            .collect::<Vec<_>>(),
        [None, Some(16.0 / 9.0)]
    );
}
