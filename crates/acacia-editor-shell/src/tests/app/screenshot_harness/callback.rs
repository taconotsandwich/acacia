use super::*;
use crate::app::action_surface::ActionSurface;
use crate::app::play_actions::script_prompt::{
    install_script_rebuild_decisions, prompt_play_rebuild_if_needed,
};
use acacia_editor_host::play_builds::check_play_builds;
use slint::SharedString;
use std::cell::{Cell, RefCell};

fn sync_hierarchy_callback_surfaces(ui: &MainWindow, session: &Rc<RefCell<EditorSession>>) {
    let snapshot = session.borrow().snapshot();
    crate::dock::sinks::sync_hierarchies(ui, &snapshot);
    crate::dock::sinks::sync_console(ui, &snapshot);
}

fn hierarchy_rows(ui: &MainWindow) -> Vec<(String, i32, bool)> {
    ui.global::<WorldHierarchyContract>()
        .get_world_hierarchy_rows()
        .iter()
        .map(|row| (row.id.to_string(), row.depth, row.selected))
        .collect()
}

fn hierarchy_row_index(ui: &MainWindow, id: &str) -> i32 {
    ui.global::<WorldHierarchyContract>()
        .get_world_hierarchy_rows()
        .iter()
        .find(|row| row.id.as_str() == id)
        .unwrap_or_else(|| panic!("hierarchy row '{id}' must be visible"))
        .index
}

fn invoke_hierarchy_drop(ui: &MainWindow, source_id: &str, target_id: &str, zone: i32) {
    let target_index = hierarchy_row_index(ui, target_id);
    ui.global::<WorldHierarchyContract>()
        .set_world_hierarchy_drag_active(true);
    assert!(ui
        .global::<WorldHierarchyContract>()
        .invoke_begin_node_drag(SharedString::from(source_id)));
    ui.global::<WorldHierarchyContract>()
        .invoke_drop_node(target_index, zone);
    assert!(
        !ui.global::<WorldHierarchyContract>()
            .get_world_hierarchy_drag_active(),
        "the generated drop callback must clear the visible drag state"
    );
}

#[test]
fn headless_slint_callbacks_drive_exact_product_state_transitions() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SwPlatform { window }))
        .expect("install the headless Slint software platform");
    let ui = MainWindow::new().expect("construct MainWindow on the headless platform");

    crate::app::controls_logic::wire_controls_logic(ActionSurface::main(&ui));
    let logic = ui.global::<crate::ControlLogic>();
    let value = Cell::new(40.0_f32);

    value.set(logic.invoke_step_value(value.get(), 0.0, 100.0, 2));
    assert_eq!(
        value.get(),
        50.0,
        "page-increment must move the exact control value across the generated Slint callback"
    );

    value.set(logic.invoke_step_value(value.get(), 0.0, 100.0, 99));
    assert_eq!(
        value.get(),
        50.0,
        "an unknown operation must cross the same callback and leave product state unchanged"
    );

    let temp = tempfile::tempdir().expect("create hierarchy callback project root");
    let project_dir = temp.path().join("hierarchy-callback-project");
    let (mut editor_session, _) =
        EditorSession::create_project(&project_dir, None).expect("create editor project");
    let initial_snapshot = editor_session.snapshot();
    let initial_roots = initial_snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.is_none())
        .collect::<Vec<_>>();
    assert_eq!(
        initial_roots.len(),
        1,
        "the project template must begin with one root"
    );
    let root_id = initial_roots[0].id.clone();
    let mut template_child_ids = initial_snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == Some(root_id.as_str()))
        .map(|node| (node.order, node.id.clone()))
        .collect::<Vec<_>>();
    template_child_ids.sort_by_key(|(order, _)| *order);
    let template_child_ids = template_child_ids
        .into_iter()
        .map(|(_, id)| id)
        .collect::<Vec<_>>();
    let (create_result, child_id) = editor_session.create_node_with_options(
        Some("Child"),
        acacia_editor::state::NewNodeParent::Under(&root_id),
        None,
        acacia_editor::state::NodeDimension::D3,
    );
    assert_eq!(
        create_result.status,
        acacia_editor::session::EditorCommandStatus::Succeeded
    );
    let child_id = child_id.expect("created child id");
    let editor_session = Rc::new(RefCell::new(editor_session));
    let last_drop_result = Rc::new(RefCell::new(None));

    crate::app::world_actions::install_drop_node_dispatch(
        ActionSurface::main(&ui),
        Rc::clone(&editor_session),
        {
            let editor_session = Rc::clone(&editor_session);
            let last_drop_result = Rc::clone(&last_drop_result);
            move |window, result, _drop| {
                sync_hierarchy_callback_surfaces(window, &editor_session);
                last_drop_result.replace(Some(result));
            }
        },
    );
    sync_hierarchy_callback_surfaces(&ui, &editor_session);

    invoke_hierarchy_drop(&ui, &child_id, &root_id, 0);
    assert_eq!(
        last_drop_result
            .borrow_mut()
            .take()
            .expect("before-drop result")
            .status,
        acacia_editor::session::EditorCommandStatus::Succeeded
    );
    let before_rows = std::iter::once((child_id.clone(), 0, true))
        .chain(std::iter::once((root_id.clone(), 0, false)))
        .chain(template_child_ids.iter().cloned().map(|id| (id, 1, false)))
        .collect::<Vec<_>>();
    assert_eq!(
        hierarchy_rows(&ui),
        before_rows,
        "Before must promote the child to a selected root before the intact original tree"
    );
    {
        let snapshot = editor_session.borrow().snapshot();
        let mut roots = snapshot
            .nodes
            .iter()
            .filter(|node| node.parent_id.is_none())
            .map(|node| (node.order, node.id.clone()))
            .collect::<Vec<_>>();
        roots.sort_by_key(|(order, _)| *order);
        assert_eq!(
            roots,
            vec![(0, child_id.clone()), (1, root_id.clone())],
            "the session-authoritative world must contain two ordered parentless roots"
        );
        assert_eq!(snapshot.selected_node_id, child_id);
    }

    assert_eq!(
        editor_session.borrow_mut().undo().status,
        acacia_editor::session::EditorCommandStatus::Succeeded
    );
    sync_hierarchy_callback_surfaces(&ui, &editor_session);
    let child_inside_rows = std::iter::once((root_id.clone(), 0, false))
        .chain(template_child_ids.iter().cloned().map(|id| (id, 1, false)))
        .chain(std::iter::once((child_id.clone(), 1, true)))
        .collect::<Vec<_>>();
    assert_eq!(
        hierarchy_rows(&ui),
        child_inside_rows,
        "Undo must restore the original parent edge after the template's existing children"
    );
    assert_eq!(
        editor_session.borrow_mut().redo().status,
        acacia_editor::session::EditorCommandStatus::Succeeded
    );
    sync_hierarchy_callback_surfaces(&ui, &editor_session);
    assert_eq!(
        hierarchy_rows(&ui),
        before_rows,
        "Redo must restore the two-root ordering"
    );

    assert_eq!(
        editor_session.borrow_mut().save_world().status,
        acacia_editor::session::EditorCommandStatus::Succeeded
    );
    let (reopened, _) =
        EditorSession::open_project(&project_dir).expect("reopen saved hierarchy project");
    editor_session.replace(reopened);
    sync_hierarchy_callback_surfaces(&ui, &editor_session);
    let persisted_rows = std::iter::once((child_id.clone(), 0))
        .chain(std::iter::once((root_id.clone(), 0)))
        .chain(template_child_ids.iter().cloned().map(|id| (id, 1)))
        .collect::<Vec<_>>();
    assert_eq!(
        hierarchy_rows(&ui)
            .iter()
            .map(|(id, depth, _)| (id.clone(), *depth))
            .collect::<Vec<_>>(),
        persisted_rows,
        "save/reopen must preserve both roots, the original subtree, and visual order"
    );

    invoke_hierarchy_drop(&ui, &child_id, &root_id, 1);
    assert_eq!(
        last_drop_result
            .borrow_mut()
            .take()
            .expect("inside-drop result")
            .status,
        acacia_editor::session::EditorCommandStatus::Succeeded
    );
    assert_eq!(
        hierarchy_rows(&ui),
        child_inside_rows,
        "Inside must reparent one root beneath the other through the callback"
    );

    invoke_hierarchy_drop(&ui, &child_id, &root_id, 2);
    assert_eq!(
        last_drop_result
            .borrow_mut()
            .take()
            .expect("after-drop result")
            .status,
        acacia_editor::session::EditorCommandStatus::Succeeded
    );
    let after_rows = std::iter::once((root_id.clone(), 0, false))
        .chain(template_child_ids.iter().cloned().map(|id| (id, 1, false)))
        .chain(std::iter::once((child_id.clone(), 0, true)))
        .collect::<Vec<_>>();
    assert_eq!(
        hierarchy_rows(&ui),
        after_rows,
        "After must promote the child to a selected root after the intact target tree"
    );

    let (create_2d_result, root_2d_id) = editor_session.borrow_mut().create_node_with_options(
        Some("Sprite Root"),
        acacia_editor::state::NewNodeParent::TopLevel,
        None,
        acacia_editor::state::NodeDimension::D2,
    );
    assert_eq!(
        create_2d_result.status,
        acacia_editor::session::EditorCommandStatus::Succeeded
    );
    let root_2d_id = root_2d_id.expect("created 2D root id");
    sync_hierarchy_callback_surfaces(&ui, &editor_session);
    let mixed_root_rows = std::iter::once((root_id.clone(), 0, false))
        .chain(template_child_ids.iter().cloned().map(|id| (id, 1, false)))
        .chain([(child_id.clone(), 0, false), (root_2d_id.clone(), 0, true)])
        .collect::<Vec<_>>();
    assert_eq!(
        hierarchy_rows(&ui),
        mixed_root_rows,
        "2D and 3D nodes must coexist as independent rendered roots without losing the template subtree"
    );
    let before_rejected_drop = editor_session.borrow().snapshot();
    let before_rejected_rows = hierarchy_rows(&ui);

    invoke_hierarchy_drop(&ui, &root_2d_id, &root_id, 1);
    let rejected = last_drop_result
        .borrow_mut()
        .take()
        .expect("mixed-dimension drop result");
    assert_eq!(
        rejected.status,
        acacia_editor::session::EditorCommandStatus::Failed
    );
    assert_eq!(
        rejected.error_kind,
        Some(acacia_editor::session::EditorCommandErrorKind::Validation)
    );
    let after_rejected_drop = editor_session.borrow().snapshot();
    assert_eq!(
        after_rejected_drop.nodes, before_rejected_drop.nodes,
        "a rejected mixed-dimension Inside drop must not mutate the world"
    );
    assert_eq!(
        after_rejected_drop.selected_node_id, before_rejected_drop.selected_node_id,
        "a rejected drop must not move selection"
    );
    assert_eq!(
        after_rejected_drop.undo_label, before_rejected_drop.undo_label,
        "a rejected drop must not add an undo command"
    );
    assert_eq!(
        after_rejected_drop.redo_label, before_rejected_drop.redo_label,
        "a rejected drop must not disturb redo history"
    );
    assert_eq!(
        hierarchy_rows(&ui),
        before_rejected_rows,
        "a rejected drop must leave every rendered hierarchy row unchanged"
    );
    assert!(
        ui.global::<LogContract>().get_log_rows().iter().any(|row| {
            row.level.as_str() == "Error"
                && row.detail.contains("Move failed")
                && row.detail.contains("2D")
                && row.detail.contains("3D")
        }),
        "the rejected UI drop must publish a visible 2D/3D validation error"
    );
}

/// The proactive stale-build gate Play raises before it enters. Drives the
/// generated dialog callbacks so the three decisions cross the same ABI the
/// shell wires them to: Play Anyway enters, Cancel stays in edit mode, and
/// Rebuild runs the builds - each leaving the overlay closed. The gate covers
/// both halves of a project's compiled code, so it also proves a Rust-only
/// project is gated on its plugin dylib and told so by name.
#[test]
fn headless_stale_script_prompt_gates_play_entry() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SwPlatform { window }))
        .expect("install the headless Slint software platform");
    let ui = MainWindow::new().expect("construct MainWindow on the headless platform");
    crate::app::controls_logic::wire_controls_logic(
        crate::app::action_surface::ActionSurface::main(&ui),
    );

    let decisions = Rc::new(RefCell::new(Vec::<&'static str>::new()));
    install_script_rebuild_decisions(
        ActionSurface::main(&ui),
        {
            let decisions = Rc::clone(&decisions);
            move |_| decisions.borrow_mut().push("rebuild")
        },
        {
            let decisions = Rc::clone(&decisions);
            move |_| decisions.borrow_mut().push("play")
        },
        || {},
    );

    let temp = tempfile::tempdir().expect("create rebuild prompt project root");
    let project_dir = temp.path().join("script-prompt-project");
    std::fs::create_dir_all(project_dir.join("assets/scripts/csharp"))
        .expect("create script source tree");

    let bridge = ui.global::<EditorBridge>();
    let actions = ui.global::<crate::EditorActions>();
    assert!(!bridge.get_script_rebuild_dialog_open());

    // A project that authors neither C# nor a native plugin must never be
    // interrupted by the gate.
    assert!(
        !prompt_play_rebuild_if_needed(&ui, check_play_builds(&project_dir)).any(),
        "a project without sources must enter play without a prompt"
    );
    assert!(!bridge.get_script_rebuild_dialog_open());

    std::fs::write(project_dir.join("assets/scripts/csharp/Player.cs"), "")
        .expect("write script source");
    let pending = prompt_play_rebuild_if_needed(&ui, check_play_builds(&project_dir));
    assert!(
        pending.scripts && !pending.native_plugins,
        "sources without a completed script build must gate the enter on the managed half alone"
    );
    assert!(bridge.get_script_rebuild_dialog_open());
    assert_eq!(
        bridge.get_script_rebuild_title().as_str(),
        "Rebuild Scripts"
    );
    assert!(
        !bridge.get_script_rebuild_reason().is_empty(),
        "the raised prompt must carry the reason Rust measured"
    );

    actions.invoke_script_rebuild_play_anyway();
    assert!(!bridge.get_script_rebuild_dialog_open());
    assert_eq!(
        decisions.borrow().as_slice(),
        ["play"],
        "Play Anyway must enter play without starting a build"
    );

    assert!(prompt_play_rebuild_if_needed(&ui, check_play_builds(&project_dir)).any());
    actions.invoke_script_rebuild_cancel();
    assert!(!bridge.get_script_rebuild_dialog_open());
    assert_eq!(
        decisions.borrow().as_slice(),
        ["play"],
        "Cancel must dismiss without entering play or starting a build"
    );

    assert!(prompt_play_rebuild_if_needed(&ui, check_play_builds(&project_dir)).any());
    actions.invoke_script_rebuild_confirm();
    assert!(!bridge.get_script_rebuild_dialog_open());
    assert_eq!(
        decisions.borrow().as_slice(),
        ["play", "rebuild"],
        "Rebuild and Play must run the builds instead of entering directly"
    );

    // A project whose gameplay lives in a Rust plugin is gated on the plugin's
    // dylib, and the prompt names the plugin instead of talking about scripts it
    // does not have.
    let native_dir = temp.path().join("native-prompt-project");
    let plugin_dir = native_dir.join("plugins/gameplay");
    std::fs::create_dir_all(plugin_dir.join("src")).expect("create plugin crate tree");
    std::fs::write(
        native_dir.join("acacia.toml"),
        "[project]\nname = \"native-prompt\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\ngameplay = { path = \"plugins/gameplay\", importers = false }\n",
    )
    .expect("write project manifest");
    std::fs::write(
        plugin_dir.join("Cargo.toml"),
        "[package]\nname = \"gameplay\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[workspace]\n",
    )
    .expect("write plugin crate manifest");
    std::fs::write(plugin_dir.join("src/lib.rs"), "").expect("write plugin source");

    let pending = prompt_play_rebuild_if_needed(&ui, check_play_builds(&native_dir));
    assert!(
        pending.native_plugins && !pending.scripts,
        "an unbuilt native plugin must gate the enter on the native half alone"
    );
    assert_eq!(
        bridge.get_script_rebuild_title().as_str(),
        "Rebuild Plugins"
    );
    assert!(
        bridge.get_script_rebuild_reason().contains("gameplay"),
        "the prompt must name the plugin that is not built: {}",
        bridge.get_script_rebuild_reason()
    );
    actions.invoke_script_rebuild_cancel();
    assert!(!bridge.get_script_rebuild_dialog_open());
    assert_eq!(
        decisions.borrow().as_slice(),
        ["play", "rebuild"],
        "Cancel must dismiss the native prompt without starting anything"
    );
}
