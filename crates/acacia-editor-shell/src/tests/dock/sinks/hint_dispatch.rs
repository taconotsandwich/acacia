use std::collections::BTreeSet;

use super::*;

/// Every refresh hint, in the order the kernel enum declares them.
fn every_hint() -> [EditorRefreshHint; 7] {
    [
        EditorRefreshHint::World,
        EditorRefreshHint::Assets,
        EditorRefreshHint::Inspector,
        EditorRefreshHint::Console,
        EditorRefreshHint::History,
        EditorRefreshHint::Project,
        EditorRefreshHint::Jobs,
    ]
}

/// The setters each hint ran when `sync_hints` was a seven-arm match over
/// `EditorRefreshHint`, transcribed verbatim from those arms. This is the
/// contract the registry-driven dispatch has to reproduce exactly: the arms are
/// gone, so this list is the only remaining statement of what they did.
fn hand_written_arm(hint: &EditorRefreshHint) -> Vec<&'static str> {
    match hint {
        EditorRefreshHint::World => vec![
            "set_world_hierarchy",
            "set_asset_structure",
            "set_history",
            "set_viewport_status",
            "set_asset_preview_context",
            "set_selection",
        ],
        EditorRefreshHint::History => vec![
            "set_world_hierarchy",
            "set_asset_structure",
            "set_history",
            "set_selection",
        ],
        EditorRefreshHint::Inspector => vec![
            "set_asset_structure",
            "set_inspector",
            "set_viewport_status",
            "set_asset_preview_context",
            "set_selection",
            "set_asset_selection",
            "set_timeline",
            "set_animation",
        ],
        EditorRefreshHint::Assets => vec![
            "set_asset_structure",
            "set_inspector",
            "set_folders",
            "set_asset_child_folders",
            "set_assets",
            "set_asset_browser_folder",
            "set_asset_selection",
            "set_asset_preview_context",
            "set_data_asset_types",
            "set_timeline",
            "set_animation",
        ],
        EditorRefreshHint::Console => vec!["set_log", "set_debugger"],
        EditorRefreshHint::Project => vec!["set_project", "set_debugger", "set_history"],
        EditorRefreshHint::Jobs => vec!["set_tasks", "set_debugger"],
    }
}

fn dispatched(hint: &EditorRefreshHint) -> Vec<&'static str> {
    hint_setters(hint).map(|setter| setter.name).collect()
}

#[test]
fn registry_dispatch_runs_exactly_the_hand_written_hint_arms() {
    for hint in every_hint() {
        let expected: BTreeSet<&str> = hand_written_arm(&hint).into_iter().collect();
        let names = dispatched(&hint);
        let observed: BTreeSet<&str> = names.iter().copied().collect();
        let missing: Vec<&str> = expected.difference(&observed).copied().collect();
        let extra: Vec<&str> = observed.difference(&expected).copied().collect();

        assert!(
            missing.is_empty() && extra.is_empty(),
            "{hint:?} hint dispatch drifted from the arm it replaced: missing {missing:?}, extra {extra:?}"
        );
        assert_eq!(
            names.len(),
            observed.len(),
            "{hint:?} hint runs a setter twice in one pass: {names:?}"
        );
    }
}

#[test]
fn asset_structure_publishes_before_the_sinks_that_read_it() {
    // Setter order inside a pass is otherwise free, but `set_inspector` and
    // `set_asset_preview_context` read the `asset-structure-*` and
    // `ui-document-selected-*` properties `set_asset_structure` publishes, so
    // the asset-structure panel has to stay ahead of both in the table. The
    // deleted arms had the same order. Publisher and readers cross the one
    // `PanelSurfaces` the pass resolved, so they read the same window's instance
    // of `AssetStructureContract` (and publish onto that window's own
    // `InspectorContract` / `AssetPreviewContract`), and the read-back is live.
    for hint in every_hint() {
        let names = dispatched(&hint);
        let Some(structure) = names.iter().position(|name| *name == "set_asset_structure") else {
            continue;
        };
        for reader in ["set_inspector", "set_asset_preview_context"] {
            if let Some(index) = names.iter().position(|name| *name == reader) {
                assert!(
                    structure < index,
                    "{hint:?} hint runs {reader} before set_asset_structure publishes: {names:?}"
                );
            }
        }
    }
}

#[test]
fn every_registry_panel_binds_its_sinks() {
    assert_eq!(verify_panel_sink_bindings(), Ok(()));

    let without_sinks: Vec<&str> = PANEL_SINKS
        .iter()
        .filter(|binding| binding.setters.is_empty())
        .map(|binding| binding.id)
        .collect();
    assert_eq!(
        without_sinks,
        vec![panels::GAME_VIEW, panels::GRAPH, panels::PROFILER],
        "only the live-telemetry panels may bind no sink"
    );
}
