use super::*;

#[test]
fn append_toast_assigns_monotonic_ids_and_records_kind_and_text() {
    let mut entries = Vec::new();
    let mut next_id = 0;

    let first = append_toast(
        &mut entries,
        &mut next_id,
        ToastKind::Info,
        "World saved".into(),
    );
    let second = append_toast(
        &mut entries,
        &mut next_id,
        ToastKind::Error,
        "Save failed: disk full".into(),
    );
    let third = append_toast(
        &mut entries,
        &mut next_id,
        ToastKind::Warn,
        "C# scripts built, but no usable script-field descriptors were found.".into(),
    );

    assert_eq!(first, 0);
    assert_eq!(second, 1);
    assert_eq!(third, 2);
    assert_eq!(next_id, 3);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].id, first);
    assert_eq!(entries[0].text, "World saved");
    assert_eq!(entries[0].kind, ToastKind::Info);
    assert_eq!(entries[1].id, second);
    assert_eq!(entries[1].text, "Save failed: disk full");
    assert_eq!(entries[1].kind, ToastKind::Error);
    assert_eq!(entries[2].id, third);
    assert_eq!(
        entries[2].text,
        "C# scripts built, but no usable script-field descriptors were found."
    );
    assert_eq!(entries[2].kind, ToastKind::Warn);
}

#[test]
fn remove_toast_drops_only_the_matching_id_and_tolerates_a_missing_one() {
    let mut entries = Vec::new();
    let mut next_id = 0;
    let first = append_toast(&mut entries, &mut next_id, ToastKind::Info, "First".into());
    let second = append_toast(&mut entries, &mut next_id, ToastKind::Info, "Second".into());

    // Dismissing a live id removes only that entry, keeping the other intact
    // (a chip's own dismiss click must not clear its siblings).
    remove_toast(&mut entries, first);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, second);

    // Dismissing an id that is no longer present (e.g. the auto-dismiss timer
    // firing just after the user already clicked the chip away) is a no-op,
    // not a panic.
    remove_toast(&mut entries, first);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, second);
}

/// INVARIANT: a successful Build Scripts completion that carries a
/// descriptor-manifest warning must also raise a `ToastKind::Warn` toast, not
/// just a buried console entry -- this is `ToastKind::Warn`'s one real
/// call site (finding: `Warn` must be wired, not left `#[allow(dead_code)]`).
/// The toast must only fire once the build itself succeeded, using the
/// `descriptor_warning` captured before `outcome` moves into
/// `apply_script_build_result_with_live_reload`.
#[test]
fn build_completion_raises_a_warn_toast_for_a_descriptor_warning_on_success() {
    let builds_src = include_str!("../../app/background_work/builds.rs");

    assert!(
        builds_src.contains("let warning = outcome.descriptor_warning.clone();"),
        "the descriptor warning must be captured before `outcome` moves into \
         apply_script_build_result_with_live_reload"
    );

    let success_arm_start = builds_src
        .find("BuildScriptsCompletion::Success { outcome, .. } =>")
        .expect("BuildScriptsCompletion::Success arm not found");
    let success_arm_end = success_arm_start
        + builds_src[success_arm_start..]
            .find("BuildScriptsCompletion::Failure")
            .expect("BuildScriptsCompletion::Failure arm not found after Success");
    let success_arm = &builds_src[success_arm_start..success_arm_end];

    let succeeded_gate = success_arm
        .find("} else {")
        .expect("the toast must be gated on the build result having succeeded");
    let toast_pos = success_arm
        .find("tick.toasts.push(tick.window, ToastKind::Warn, warning);")
        .expect("builds.rs must raise a ToastKind::Warn toast for descriptor_warning");
    assert!(
        succeeded_gate < toast_pos,
        "the warn toast must be inside the successful-result branch"
    );
    assert!(
        success_arm[..toast_pos].contains("if let Some(warning) = warning {"),
        "the warn toast must be gated on descriptor_warning being present"
    );
}

// --- Assets panel dogfood findings (E4, N18, E27, E28) -----------------------

/// INVARIANT (findings E4, N18): every place the Assets panel renders a
/// direct-child asset count -- the folder-pane tree, the list-view child-folder
/// row, and the grid-view folder-tile hover tooltip -- must go through the
/// shared `AssetText.asset-count-label` pure function so "1 asset" / "N assets"
/// reads identically everywhere, instead of three independently hand-rolled
/// ternaries (one of which, the grid tile, used to render the ungrammatical
/// "1 assets"). The grid tile's count moved off its (now single-line) caption
/// into the tile tooltip, but still routes through the same helper.
#[test]
fn asset_counts_share_the_singular_plural_theme_helper() {
    let theme_src = include_str!("../../../ui/theme.slint");
    let assets_src = super::assets_ui_source();

    assert!(
        theme_src.contains("public pure function asset-count-label(count: int) -> string"),
        "AssetText must expose a shared asset-count-label(count) formatter"
    );

    // All three call sites route through the shared helper.
    assert_eq!(
        assets_src.matches("AssetText.asset-count-label(").count(),
        3,
        "the folder-pane row, list-view child-folder row, and grid-view \
         folder-tile tooltip must all call AssetText.asset-count-label"
    );

    // Tombstones: none of the old hand-rolled formats survive.
    assert!(
        !assets_src.contains("\"\\{row.asset-count}\""),
        "the folder-pane row must not hand-roll a bare-integer count anymore"
    );
    assert!(
        !assets_src.contains("\"\\{folder.asset-count}\""),
        "the list-view child-folder row must not hand-roll a bare-integer count anymore"
    );
    assert!(
        !assets_src.contains("\"\\{folder.asset-count} assets\""),
        "the grid-view folder tile must not hand-roll its own (buggy) pluralization"
    );

    // The grid tile's hover tooltip keeps its separate zero-state "Folder" text
    // (not part of the E4 bug); the other two rows keep their empty zero-state.
    assert!(
        assets_src.contains("AssetText.asset-count-label(folder.asset-count) : \"Folder\""),
        "the grid-view folder-tile tooltip must keep its zero-state \"Folder\" text"
    );
}

/// INVARIANT (finding E27): the Assets panel's "+ Create"/background context
/// menu must group creation, import/maintenance, and view-mode as visibly
/// separate concerns, mirroring the already-correct MenuBar Assets menu
/// (main.slint). Creation entries nest under a "Create" submenu, "New Data
/// Asset" is its own nested submenu with an inline disabled hint (never a bare
/// disabled sibling item), and the grid/list toggle lives in its own "View"
/// submenu instead of sitting flat among database-maintenance actions.
#[test]
fn assets_browser_context_menu_groups_create_import_and_view_as_separate_submenus() {
    let assets_src = super::assets_ui_source();

    assert!(
        assets_src.contains("Menu {\n                    title: \"Create\";"),
        "creation entries must nest under their own \"Create\" submenu, matching \
         the MenuBar's Assets > Create submenu"
    );
    assert!(
        assets_src.contains("Menu {\n                        title: \"New Data Asset\";"),
        "\"New Data Asset\" must be its own nested submenu (one item per \
         harvested type), not a flat disabled sibling item"
    );
    assert!(
        assets_src.contains("title: \"Run Build Scripts to add types\";\n                            enabled: false;"),
        "the empty New Data Asset submenu must explain itself, matching \
         main.slint's disabled hint instead of a bare unexplained item"
    );
    assert!(
        !assets_src.contains("title: \"New Data Asset\";\n                    enabled: false;"),
        "the old flat unexplained disabled \"New Data Asset\" item must be gone"
    );
    assert!(
        assets_src.contains("Menu {\n                    title: \"View\";"),
        "Thumbnail Grid / Dense List must move into their own \"View\" submenu, \
         separated from creation and database maintenance"
    );

    // The View submenu must come after (not interleaved with) the database
    // maintenance items, so the three concerns read top-to-bottom as separate
    // groups: Create, Import, [separator], maintenance, [separator], View.
    let maintenance_idx = assets_src
        .find("title: \"Reimport Stale Assets\";")
        .expect("Reimport Stale Assets must still be present");
    let view_idx = assets_src
        .find("Menu {\n                    title: \"View\";")
        .expect("View submenu must be present");
    assert!(
        view_idx > maintenance_idx,
        "the View submenu must come after the database-maintenance group, not \
         mixed in with it"
    );

    // No creation/maintenance/view callback was dropped in the regroup.
    for callback in [
        "EditorActions.create-folder();",
        "EditorActions.create-material();",
        "EditorActions.create-data-asset(type-name);",
        "EditorActions.create-animation-clip();",
        "EditorActions.create-timeline();",
        "EditorActions.create-ui-document();",
        "EditorActions.create-script();",
        "EditorActions.create-primitive-mesh(\"cube\");",
        "EditorActions.create-primitive-mesh(\"sphere\");",
        "EditorActions.create-primitive-mesh(\"plane\");",
        "EditorActions.create-primitive-mesh(\"capsule\");",
        "EditorActions.import-asset();",
        "EditorActions.refresh-assets();",
        "EditorActions.reimport-stale-assets();",
        "AssetsContract.assets-list-view = false;",
        "AssetsContract.assets-list-view = true;",
    ] {
        assert!(
            assets_src.contains(callback),
            "regrouping the browser context menu must not drop the `{callback}` wire"
        );
    }
}

/// INVARIANT (finding E28, rename-on-create half): a freshly created script
/// must land with its name field focused for immediate rename, the same way
/// hierarchy's F2 inline rename works. `on_create_script` stamps a pending
/// path onto the bridge once the asset is created+revealed, and the inspector
/// header's name field steals focus the moment the just-created asset becomes
/// the live inspector target, then self-clears so it only fires once.
#[test]
fn create_script_stamps_a_pending_rename_path_that_the_name_field_consumes_once() {
    let bridge_src = super::bridge_ui_source();
    let core_src = include_str!("../../app/asset_create_actions/core.rs");
    let inspector_src = super::inspector_ui_source();

    assert!(
        bridge_src.contains("in-out property <string> pending-asset-rename-path;"),
        "EditorBridge must expose a pending-asset-rename-path transient property"
    );

    assert!(
        core_src.contains("set_pending_asset_rename_path(SharedString::from(path))"),
        "on_create_script must stamp the freshly created script's path onto \
         pending-asset-rename-path after revealing it"
    );

    // A failed create must not leave the flag lingering: it would later steal
    // focus into the rename editor on an unrelated selection that happens to
    // match the never-created path. `on_create_script` must capture the
    // `run_command` result and only stamp behind the same
    // `status != EditorCommandStatus::Failed` gate `on_create_folder` and
    // `on_create_data_asset` (via `reveal_created_asset`) already use.
    let script_fn_start = core_src
        .find("bridge.on_create_script({")
        .expect("on_create_script wiring not found in core.rs");
    let script_fn_end = script_fn_start
        + core_src[script_fn_start..]
            .find("\n    });\n")
            .expect("on_create_script wiring never closes");
    let script_fn_body = &core_src[script_fn_start..script_fn_end];
    assert!(
        script_fn_body.contains("let result = run_command("),
        "on_create_script must capture the run_command result instead of discarding it"
    );
    let stamp_pos = script_fn_body
        .find("set_pending_asset_rename_path(SharedString::from(path));")
        .expect("on_create_script must still stamp pending_asset_rename_path");
    let guard_pos = script_fn_body
        .rfind("if result.status != EditorCommandStatus::Failed {")
        .expect("on_create_script must gate the stamp on the create having succeeded");
    assert!(
        guard_pos < stamp_pos,
        "the success gate must wrap the pending-rename-path stamp"
    );

    assert!(
        inspector_src.contains("name-field := FlatField {"),
        "the inspector header name field must have an id so a changed handler \
         can steal its focus"
    );
    assert!(
        inspector_src.contains("changed commit-stamp =>")
            && inspector_src.contains("EditorBridge.pending-asset-rename-path != \"\"")
            && inspector_src.contains(
                "EditorBridge.selected-asset-path == EditorBridge.pending-asset-rename-path"
            )
            && inspector_src.contains("name-field.focus();"),
        "the name field must watch commit-stamp (the inspector target id + type) \
         and steal focus once the pending rename path becomes the live target"
    );
    assert!(
        inspector_src.contains("EditorBridge.pending-asset-rename-path = \"\";"),
        "the name field's changed handler must clear the pending flag so it \
         only fires once per creation"
    );
}

/// INVARIANT (finding E28, tooltip half): asset name labels that elide under
/// truncation (the grid asset-tile caption and the list-view row label) must
/// show the untruncated name in a hover tooltip, mirroring hierarchy.slint's
/// existing TooltipBubble-per-row pattern. The grid folder tile carries its own
/// hover tooltip too, since collapsing to a single caption line moved the
/// folder's direct-child count off the tile and into that tooltip.
#[test]
fn asset_name_labels_show_a_full_name_tooltip_on_hover() {
    let assets_src = super::assets_ui_source();

    assert!(
        assets_src.contains("TooltipBubble"),
        "assets.slint must import and use TooltipBubble for the truncated name labels"
    );
    assert_eq!(
        assets_src.matches("TooltipBubble {").count(),
        3,
        "exactly three TooltipBubble instances: the grid asset-tile name, the \
         grid folder tile's count/\"Folder\" caption, and the list-view row name"
    );
    assert_eq!(
        assets_src.matches("shown: grid-touch.has-hover").count(),
        1,
        "the grid asset tile's name tooltip must show while its tile is hovered"
    );
    assert_eq!(
        assets_src
            .matches("shown: folder-grid-touch.has-hover")
            .count(),
        1,
        "the grid folder tile's tooltip must show while its tile is hovered"
    );
    assert_eq!(
        assets_src.matches("shown: list-touch.has-hover").count(),
        1,
        "the list row's name tooltip must show while its row is hovered"
    );
}

/// INVARIANT: the grid-view hover bubbles must anchor to their OWN tile
/// (`parent`), not to the AssetGridView root. Anchoring `y` against `root`
/// dropped every tooltip below the whole pane instead of under the hovered
/// tile; each bubble now hangs off `parent.height` and centers its `x` under
/// the tile like the shared widget tooltips. Left-pinning the bubble at the
/// tile corner let the painted 260px bubble extend far right of a narrow tile,
/// so the canvas clamp is gone and TooltipLayer's window clamp keeps it
/// on-screen.
#[test]
fn grid_tooltips_anchor_to_their_tile_not_the_view_root() {
    let grid_src = include_str!("../../../ui/panels/asset_grid.slint");

    assert!(
        !grid_src.contains("y: root.height + 3px"),
        "grid tile tooltips must not anchor y to the view root (drops below the whole pane)"
    );
    assert_eq!(
        grid_src.matches("y: parent.height + 3px").count(),
        2,
        "both grid tooltips (folder tile and asset tile) must anchor y to their own tile"
    );
    // Whitespace-collapse so the bubble's centered `x` can be pinned together
    // with its tooltip `y` in one needle. That combination is unique to the two
    // bubbles: the large grid-tile Icon centers its `x` the same way but pairs
    // it with a vertically-centered `y`, so it is not counted here.
    let squished: String = grid_src.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(
        squished
            .matches("x: (parent.width - self.width) / 2; y: parent.height + 3px;")
            .count(),
        2,
        "both grid tooltips must center x under their own tile like the shared widget tooltips"
    );
    assert!(
        !grid_src.contains("grid-canvas.width - parent.x"),
        "the canvas x-clamp must be gone; TooltipLayer's window clamp handles screen edges"
    );
}

/// INVARIANT (Unity Project-window density control): the thumbnail-zoom footer
/// slider is the ONLY grid/list control. The two header view-toggle FlatButtons
/// are gone, so both slider handlers (`moved`/`edited`) must set BOTH
/// `asset-thumb-zoom` AND `assets-list-view` (list at the clamped minimum, 0.7),
/// the footer band is no longer gated on `assets-list-view` (it shows in both
/// modes), and the right-click View menu normalizes the zoom so the slider and
/// browser density stay consistent.
#[test]
fn zoom_slider_is_the_single_grid_list_control() {
    let assets_src = super::assets_ui_source();

    // The two header view-toggle FlatButtons are removed: no header tooltip or
    // active-state binding for the grid/list mode survives (the mode words now
    // live only in the right-click View menu as MenuItem titles).
    assert!(
        !assets_src.contains("tooltip: \"Thumbnail Grid\""),
        "the header Thumbnail Grid toggle button must be removed"
    );
    assert!(
        !assets_src.contains("tooltip: \"Dense List\""),
        "the header Dense List toggle button must be removed"
    );
    assert!(
        !assets_src.contains("active: !AssetsContract.assets-list-view")
            && !assets_src.contains("active: AssetsContract.assets-list-view"),
        "no header active-state view toggle may remain -- density is the slider's job"
    );

    // Both slider handlers write BOTH the zoom and the derived mode: the slider
    // is the single grid/list control, list-at-minimum (0.7 after the clamp).
    assert_eq!(
        assets_src
            .matches("AssetsContract.assets-list-view = v <= 0.7;")
            .count(),
        2,
        "both the moved() and edited() slider handlers must derive list mode from \
         the scrub value (list at the clamped 0.7 minimum)"
    );
    assert!(
        assets_src.contains("AssetsContract.asset-thumb-zoom = v;"),
        "the slider handlers must still stream the zoom value"
    );

    // The footer band is unconditional now: it is no longer gated on the list
    // view, and footer-height is a flat status-strip band in both modes. (The
    // `if AssetsContract.assets-list-view: AssetListView` content switcher in
    // asset_content.slint is a different gate and stays -- so this asserts the
    // specific `... : Rectangle` footer band, not the general substring.)
    assert!(
        !assets_src.contains("if !AssetsContract.assets-list-view: Rectangle {"),
        "the zoom footer Rectangle must not be gated on assets-list-view anymore \
         -- it is visible in both grid and list mode"
    );
    assert!(
        assets_src.contains("property <length> footer-height: Theme.status-height;"),
        "footer-height must be an unconditional status-strip band, not a \
         list-view-gated ternary"
    );

    // The View menu items normalize the zoom so the footer slider tracks the mode.
    assert!(
        assets_src.contains("AssetsContract.asset-thumb-zoom = 1.0;"),
        "the Thumbnail Grid menu item must reset the zoom to 1.0"
    );
    assert!(
        assets_src.contains("AssetsContract.asset-thumb-zoom = 0.7;"),
        "the Dense List menu item must snap the zoom to the 0.7 slider minimum"
    );
}

/// INVARIANT (Unity Project-window footer path): the useless header breadcrumb is
/// gone and the location/selection text lives in the footer strip instead. The
/// footer caption shows the live `selected-asset-path` when one is selected and
/// otherwise falls back to the current folder scope as `Assets/<folder>` -- with
/// NO spaces around the slash (the old spaced " / " concatenation is retired).
#[test]
fn footer_path_caption_shows_selection_then_folder_fallback() {
    let assets_src = super::assets_ui_source();

    // The header breadcrumb (and its spaced " / " concatenation) is removed.
    assert!(
        !assets_src.contains("\"Assets / \""),
        "the spaced header breadcrumb concatenation must be gone"
    );

    // The footer caption prefers the live selection path from the status sink.
    assert!(
        assets_src.contains("EditorBridge.selected-asset-path != \"\""),
        "the footer caption must show selected-asset-path when one is selected"
    );
    // Its fallback is the current folder scope with a spaceless slash.
    assert!(
        assets_src.contains("\"Assets/\" + AssetsContract.asset-browser-folder"),
        "the footer caption must fall back to Assets/<folder> with no spaces around \
         the slash"
    );
}
