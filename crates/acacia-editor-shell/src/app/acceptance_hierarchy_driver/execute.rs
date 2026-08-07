use std::{
    cell::{Cell, RefCell},
    path::{Component, Path, PathBuf},
    rc::Rc,
};

use acacia_editor::{
    session::{EditorCommandStatus, EditorSession},
    state::DropPosition,
};
use acacia_project::manifest::ProjectManifest;
use slint::{
    platform::{
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        Platform, WindowAdapter,
    },
    ComponentHandle, Model, SharedString,
};

use crate::{EditorBridge, LogContract, MainWindow, WorldHierarchyContract};

use super::{
    projection::{project_command, project_state, WorldMetadata},
    protocol::{
        CallbackDropZone, DriverErrorCode, DriverErrorProjection, HierarchyCallbackObservation,
        HierarchyCallbackRequest, UiDiagnosticProjection, UiHierarchyRowProjection,
    },
};

struct SoftwarePlatform {
    window: Rc<MinimalSoftwareWindow>,
}

impl Platform for SoftwarePlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
}

#[derive(Clone, Debug)]
struct DropInvocation {
    source_id: String,
    target_id: String,
    drop_zone: CallbackDropZone,
}

pub(super) fn execute(
    request: &HierarchyCallbackRequest,
) -> Result<HierarchyCallbackObservation, DriverErrorProjection> {
    let (project_root, world_path) = validate_paths(request)?;
    let source = acacia_node::read_node_file(&world_path).map_err(|error| {
        fault(
            DriverErrorCode::InvalidWorldPath,
            format!("failed to read '{}': {error}", world_path.display()),
        )
    })?;
    let node_file = acacia_node::parse_node_file(&source).map_err(|error| {
        fault(
            DriverErrorCode::InvalidWorldPath,
            format!("failed to parse '{}': {error}", world_path.display()),
        )
    })?;
    let metadata = WorldMetadata::from_node_file(&node_file);
    let (mut session, _) = EditorSession::open_project(&project_root).map_err(|error| {
        fault(
            DriverErrorCode::ProjectOpenFailed,
            format!("failed to open '{}': {error}", project_root.display()),
        )
    })?;
    apply_initial_selection(&mut session, request.selected_node_id.as_deref())?;
    validate_node_ids(&session, request)?;

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SoftwarePlatform { window })).map_err(|error| {
        fault(
            DriverErrorCode::HeadlessPlatformFailed,
            format!("failed to install headless Slint platform: {error}"),
        )
    })?;
    let ui = MainWindow::new().map_err(|error| {
        fault(
            DriverErrorCode::HeadlessPlatformFailed,
            format!("failed to construct MainWindow: {error}"),
        )
    })?;
    let session = Rc::new(RefCell::new(session));
    sync_callback_surfaces(&ui, &session);

    let before_snapshot = session.borrow().snapshot();
    let before = project_state(&before_snapshot, &metadata)?;
    let rows_before = hierarchy_rows(&ui);
    let diagnostics_before = diagnostic_rows(&ui);
    let target_index = hierarchy_row_index(&ui, &request.target_id)?;
    let invocation_count = Rc::new(Cell::new(0_u32));
    let invocation = Rc::new(RefCell::new(None));
    let command = Rc::new(RefCell::new(None));

    super::super::world_actions::install_drop_node_dispatch(
        crate::app::action_surface::ActionSurface::main(&ui),
        {
            let session = Rc::clone(&session);
            let invocation_count = Rc::clone(&invocation_count);
            let invocation = Rc::clone(&invocation);
            let command = Rc::clone(&command);
            move |window, source_id, target_id, position| {
                invocation_count.set(invocation_count.get().saturating_add(1));
                invocation.replace(Some(DropInvocation {
                    source_id: source_id.clone(),
                    target_id: target_id.clone(),
                    drop_zone: callback_zone(position),
                }));
                let result = session
                    .borrow_mut()
                    .move_node(&source_id, &target_id, position);
                sync_callback_surfaces(window, &session);
                command.replace(Some(result));
            }
        },
    );

    ui.global::<WorldHierarchyContract>()
        .set_world_hierarchy_drag_active(true);
    ui.global::<WorldHierarchyContract>().invoke_drop_node(
        SharedString::from(request.source_id.as_str()),
        target_index,
        zone_code(request.drop_zone),
    );

    let invocation = invocation.borrow_mut().take().ok_or_else(|| {
        fault(
            DriverErrorCode::CallbackNotDispatched,
            "WorldHierarchyContract.drop-node did not dispatch",
        )
    })?;
    let command = command.borrow_mut().take().ok_or_else(|| {
        fault(
            DriverErrorCode::CallbackNotDispatched,
            "WorldHierarchyContract.drop-node dispatched without a command result",
        )
    })?;
    let after_snapshot = session.borrow().snapshot();
    let after = project_state(&after_snapshot, &metadata)?;
    let rows_after = hierarchy_rows(&ui);
    let diagnostics_after = diagnostic_rows(&ui);
    let appended_diagnostics = appended_diagnostics(&diagnostics_before, &diagnostics_after)?;
    Ok(HierarchyCallbackObservation {
        callback_invocation_count: invocation_count.get(),
        source_id: invocation.source_id,
        target_id: invocation.target_id,
        drop_zone: invocation.drop_zone,
        before,
        after,
        rows_before,
        rows_after,
        appended_diagnostics,
        command: project_command(command),
        drag_active_after: ui
            .global::<WorldHierarchyContract>()
            .get_world_hierarchy_drag_active(),
    })
}

fn validate_paths(
    request: &HierarchyCallbackRequest,
) -> Result<(PathBuf, PathBuf), DriverErrorProjection> {
    if !request.project_root.is_absolute() {
        return Err(fault(
            DriverErrorCode::InvalidProjectRoot,
            "projectRoot must be absolute",
        ));
    }
    let project_root = request.project_root.canonicalize().map_err(|error| {
        fault(
            DriverErrorCode::InvalidProjectRoot,
            format!(
                "failed to canonicalize '{}': {error}",
                request.project_root.display()
            ),
        )
    })?;
    if project_root != request.project_root {
        return Err(fault(
            DriverErrorCode::InvalidProjectRoot,
            format!(
                "projectRoot must already be canonical: expected '{}'",
                project_root.display()
            ),
        ));
    }
    if !project_root.is_dir() {
        return Err(fault(
            DriverErrorCode::InvalidProjectRoot,
            "projectRoot must name a directory",
        ));
    }
    let manifest = ProjectManifest::load(&project_root).map_err(|error| {
        fault(
            DriverErrorCode::InvalidProjectRoot,
            format!("failed to load project manifest: {error}"),
        )
    })?;
    let startup_world = manifest.build.startup_world.as_deref().ok_or_else(|| {
        fault(
            DriverErrorCode::InvalidWorldPath,
            "project manifest has no startup world",
        )
    })?;
    if Path::new(startup_world) != request.world_relative_path {
        return Err(fault(
            DriverErrorCode::InvalidWorldPath,
            format!("worldRelativePath must equal the manifest startup world '{startup_world}'"),
        ));
    }
    if request.world_relative_path.is_absolute()
        || request
            .world_relative_path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(fault(
            DriverErrorCode::InvalidWorldPath,
            "worldRelativePath must contain only normal relative components",
        ));
    }
    let world_path = project_root
        .join(&request.world_relative_path)
        .canonicalize()
        .map_err(|error| {
            fault(
                DriverErrorCode::InvalidWorldPath,
                format!(
                    "failed to canonicalize '{}': {error}",
                    request.world_relative_path.display()
                ),
            )
        })?;
    if !world_path.starts_with(&project_root) || !world_path.is_file() {
        return Err(fault(
            DriverErrorCode::InvalidWorldPath,
            "worldRelativePath must resolve to a regular file inside projectRoot",
        ));
    }
    Ok((project_root, world_path))
}

fn apply_initial_selection(
    session: &mut EditorSession,
    selected_node_id: Option<&str>,
) -> Result<(), DriverErrorProjection> {
    let Some(selected_node_id) = selected_node_id else {
        return Ok(());
    };
    if !session
        .snapshot()
        .nodes
        .iter()
        .any(|node| node.id == selected_node_id)
    {
        return Err(fault(
            DriverErrorCode::SelectionSetupFailed,
            format!("selected node '{selected_node_id}' does not exist"),
        ));
    }
    let result = session.select_node(selected_node_id);
    if result.status != EditorCommandStatus::Succeeded {
        return Err(fault(
            DriverErrorCode::SelectionSetupFailed,
            format!(
                "failed to select node '{selected_node_id}': {}",
                result.message
            ),
        ));
    }
    Ok(())
}

fn validate_node_ids(
    session: &EditorSession,
    request: &HierarchyCallbackRequest,
) -> Result<(), DriverErrorProjection> {
    let snapshot = session.snapshot();
    for (label, id) in [
        ("sourceId", request.source_id.as_str()),
        ("targetId", request.target_id.as_str()),
    ] {
        if !snapshot.nodes.iter().any(|node| node.id == id) {
            return Err(fault(
                DriverErrorCode::CallbackTargetMissing,
                format!("{label} node '{id}' does not exist"),
            ));
        }
    }
    Ok(())
}

fn sync_callback_surfaces(ui: &MainWindow, session: &Rc<RefCell<EditorSession>>) {
    let snapshot = session.borrow().snapshot();
    crate::dock::sinks::sync_hierarchies(ui, &snapshot);
    crate::dock::sinks::sync_console(ui, &snapshot);
}

fn hierarchy_row_index(ui: &MainWindow, target_id: &str) -> Result<i32, DriverErrorProjection> {
    ui.global::<WorldHierarchyContract>()
        .get_world_hierarchy_rows()
        .iter()
        .find(|row| row.id.as_str() == target_id)
        .map(|row| row.index)
        .ok_or_else(|| {
            fault(
                DriverErrorCode::CallbackTargetMissing,
                format!("targetId node '{target_id}' is not a visible hierarchy row"),
            )
        })
}

fn hierarchy_rows(ui: &MainWindow) -> Vec<UiHierarchyRowProjection> {
    ui.global::<WorldHierarchyContract>()
        .get_world_hierarchy_rows()
        .iter()
        .map(|row| UiHierarchyRowProjection {
            id: row.id.to_string(),
            name: row.name.to_string(),
            depth: row.depth,
            selected: row.selected,
            index: row.index,
            has_children: row.has_children,
            expanded: row.expanded,
            active: row.active,
            script_count: row.script_count,
            issue_count: row.issue_count,
            issue_tooltip: row.issue_tooltip.to_string(),
            icon_token: row.icon_token.to_string(),
        })
        .collect()
}

fn diagnostic_rows(ui: &MainWindow) -> Vec<UiDiagnosticProjection> {
    ui.global::<LogContract>()
        .get_log_rows()
        .iter()
        .map(|row| UiDiagnosticProjection {
            level: row.level.to_string(),
            summary: row.summary.to_string(),
            detail: row.detail.to_string(),
            source: row.source.to_string(),
        })
        .collect()
}

fn appended_diagnostics(
    before: &[UiDiagnosticProjection],
    after: &[UiDiagnosticProjection],
) -> Result<Vec<UiDiagnosticProjection>, DriverErrorProjection> {
    if !after.starts_with(before) {
        return Err(fault(
            DriverErrorCode::ProjectionFailed,
            "existing public log rows changed while deriving appended diagnostics",
        ));
    }
    Ok(after[before.len()..].to_vec())
}

fn callback_zone(position: DropPosition) -> CallbackDropZone {
    match position {
        DropPosition::Before => CallbackDropZone::Before,
        DropPosition::Inside => CallbackDropZone::Inside,
        DropPosition::After => CallbackDropZone::After,
    }
}

const fn zone_code(zone: CallbackDropZone) -> i32 {
    match zone {
        CallbackDropZone::Before => 0,
        CallbackDropZone::Inside => 1,
        CallbackDropZone::After => 2,
    }
}

fn fault(code: DriverErrorCode, message: impl Into<String>) -> DriverErrorProjection {
    DriverErrorProjection::new(code, message)
}
