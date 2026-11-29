use std::collections::BTreeMap;

use acacia_editor::{
    host::EditorHost,
    panels::{self, PanelAvailability, PanelDescriptor},
    session::{EditorCommandStatus, EditorRefreshHint, EditorSession},
    state::EditorPanelSnapshot,
    viewport::{
        ViewportOverlayPlane, ViewportPayloadRoute, ViewportPresentationSurface, ViewportReadiness,
        ViewportSurfaceKind, ViewportTextureId,
    },
};
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue, routes::api};

#[derive(Clone, Debug, Eq, PartialEq)]
struct PanelRow {
    id: String,
    label: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PanelSelection {
    id: String,
    label: String,
    kind: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct PanelProjection {
    rows: Vec<PanelRow>,
    selection: Option<PanelSelection>,
    status: String,
}

#[derive(Debug)]
struct HeadlessPanelState {
    descriptor: PanelDescriptor,
    refresh: Vec<EditorRefreshHint>,
    projection: PanelProjection,
    presentation_surface: Option<ViewportPresentationSurface>,
    hint_updates: usize,
}

impl HeadlessPanelState {
    fn new(descriptor: PanelDescriptor, snapshot: &EditorPanelSnapshot) -> Self {
        Self {
            descriptor,
            refresh: descriptor.refresh.to_vec(),
            projection: panel_projection(descriptor.id, snapshot),
            presentation_surface: presentation_surface(descriptor.id),
            hint_updates: 0,
        }
    }
}

struct HeadlessPanelConsumer {
    host: EditorHost,
    panels: BTreeMap<&'static str, HeadlessPanelState>,
}

impl HeadlessPanelConsumer {
    fn new(snapshot: &EditorPanelSnapshot) -> Self {
        let panels = panels::PANELS
            .iter()
            .map(|descriptor| {
                (
                    descriptor.id,
                    HeadlessPanelState::new(*descriptor, snapshot),
                )
            })
            .collect();
        let consumer = Self {
            host: EditorHost::new(),
            panels,
        };
        panels::verify_panel_bindings(consumer.bound_ids())
            .expect("the headless consumer must bind the complete registry");
        consumer
    }

    fn bound_ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.panels.keys().copied()
    }

    fn panel(&self, id: &str) -> &HeadlessPanelState {
        self.panels
            .get(id)
            .unwrap_or_else(|| panic!("panel '{id}' is not bound"))
    }

    fn dispatch(
        &mut self,
        session: &mut EditorSession,
        request: EditorHostRequest,
    ) -> DispatchObservation {
        let response = self.host.dispatch(session, request);
        let hints = decode_refresh_hints(&response.refresh_hints);
        let updated = self.sync_hints(&session.snapshot(), &hints);
        DispatchObservation {
            response,
            hints,
            updated,
        }
    }

    fn sync_hints(
        &mut self,
        snapshot: &EditorPanelSnapshot,
        hints: &[EditorRefreshHint],
    ) -> Vec<&'static str> {
        let mut updated = Vec::new();
        for descriptor in panels::PANELS {
            let state = self
                .panels
                .get_mut(descriptor.id)
                .expect("verified panel binding must remain present");
            if state.refresh.iter().any(|hint| hints.contains(hint)) {
                state.projection = panel_projection(state.descriptor.id, snapshot);
                state.hint_updates += 1;
                updated.push(state.descriptor.id);
            }
        }
        updated
    }
}

struct DispatchObservation {
    response: EditorHostResponse,
    hints: Vec<EditorRefreshHint>,
    updated: Vec<&'static str>,
}

fn decode_refresh_hints(names: &[String]) -> Vec<EditorRefreshHint> {
    names
        .iter()
        .map(|name| match name.as_str() {
            "World" => EditorRefreshHint::World,
            "Assets" => EditorRefreshHint::Assets,
            "Inspector" => EditorRefreshHint::Inspector,
            "Console" => EditorRefreshHint::Console,
            "History" => EditorRefreshHint::History,
            "Project" => EditorRefreshHint::Project,
            "Jobs" => EditorRefreshHint::Jobs,
            unknown => panic!("unknown public refresh hint '{unknown}'"),
        })
        .collect()
}

fn panel_projection(id: &str, snapshot: &EditorPanelSnapshot) -> PanelProjection {
    match id {
        panels::WORLD_HIERARCHY => PanelProjection {
            rows: node_rows(snapshot),
            selection: node_selection(snapshot),
            status: snapshot.viewport_status.clone(),
        },
        panels::ASSET_STRUCTURE => PanelProjection {
            rows: node_rows(snapshot)
                .into_iter()
                .chain(asset_rows(snapshot))
                .collect(),
            selection: asset_selection(snapshot).or_else(|| node_selection(snapshot)),
            status: snapshot.asset_browser_folder.clone(),
        },
        panels::VIEWPORT => PanelProjection {
            selection: node_selection(snapshot),
            status: snapshot.viewport_status.clone(),
            ..PanelProjection::default()
        },
        panels::ASSET_PREVIEW => PanelProjection {
            selection: asset_selection(snapshot),
            status: snapshot.selected_asset_id.clone(),
            ..PanelProjection::default()
        },
        panels::GAME_VIEW => PanelProjection {
            status: "runtime presentation".to_string(),
            ..PanelProjection::default()
        },
        panels::GRAPH => PanelProjection {
            selection: asset_selection(snapshot),
            ..PanelProjection::default()
        },
        panels::INSPECTOR => PanelProjection {
            rows: snapshot
                .inspector_fields
                .iter()
                .enumerate()
                .map(|(index, field)| PanelRow {
                    id: format!("{}:{index}", field.group),
                    label: format!("{}: {}", field.name, field.value),
                })
                .collect(),
            selection: inspector_selection(snapshot),
            status: snapshot.inspector_target_type.clone(),
        },
        panels::ASSETS => PanelProjection {
            rows: asset_rows(snapshot),
            selection: asset_selection(snapshot),
            status: snapshot.asset_browser_folder.clone(),
        },
        panels::LOG => PanelProjection {
            rows: console_rows(snapshot),
            status: snapshot.console_entries.len().to_string(),
            ..PanelProjection::default()
        },
        panels::DEBUGGER => PanelProjection {
            rows: console_rows(snapshot),
            status: format!("{} jobs", snapshot.jobs.len()),
            ..PanelProjection::default()
        },
        panels::INPUT_DEBUGGER => PanelProjection {
            rows: acacia_editor::presentation::activity::input_debugger_rows(snapshot)
                .into_iter()
                .enumerate()
                .map(|(index, row)| PanelRow {
                    id: index.to_string(),
                    label: format!("{}: {} {}", row.label, row.value, row.detail),
                })
                .collect(),
            status: acacia_editor::presentation::activity::input_debugger_status(snapshot),
            ..PanelProjection::default()
        },
        panels::PROFILER => PanelProjection::default(),
        panels::TIMELINE => PanelProjection {
            status: format!("selected={}", snapshot.timeline_panel.is_some()),
            ..PanelProjection::default()
        },
        panels::ANIMATION => PanelProjection {
            status: format!("selected={}", snapshot.animation_panel.is_some()),
            ..PanelProjection::default()
        },
        panels::BUILD => PanelProjection {
            status: format!("{}|{}", snapshot.project_name, snapshot.project_path),
            ..PanelProjection::default()
        },
        panels::TASKS => PanelProjection {
            status: format!("{} jobs", snapshot.jobs.len()),
            ..PanelProjection::default()
        },
        unknown => panic!("registry contains unbound panel projection '{unknown}'"),
    }
}

fn node_rows(snapshot: &EditorPanelSnapshot) -> Vec<PanelRow> {
    snapshot
        .nodes
        .iter()
        .map(|node| PanelRow {
            id: node.id.clone(),
            label: node.name.clone(),
        })
        .collect()
}

fn asset_rows(snapshot: &EditorPanelSnapshot) -> Vec<PanelRow> {
    snapshot
        .assets
        .iter()
        .map(|asset| PanelRow {
            id: asset.id.clone(),
            label: asset.name.clone(),
        })
        .collect()
}

fn console_rows(snapshot: &EditorPanelSnapshot) -> Vec<PanelRow> {
    snapshot
        .console_entries
        .iter()
        .enumerate()
        .map(|(index, entry)| PanelRow {
            id: format!("{}:{index}", entry.source),
            label: entry.message.clone(),
        })
        .collect()
}

fn node_selection(snapshot: &EditorPanelSnapshot) -> Option<PanelSelection> {
    snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .map(|node| PanelSelection {
            id: node.id.clone(),
            label: node.name.clone(),
            kind: "node".to_string(),
        })
}

fn asset_selection(snapshot: &EditorPanelSnapshot) -> Option<PanelSelection> {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .map(|asset| PanelSelection {
            id: asset.id.clone(),
            label: asset.name.clone(),
            kind: "asset".to_string(),
        })
}

fn inspector_selection(snapshot: &EditorPanelSnapshot) -> Option<PanelSelection> {
    match snapshot.inspector_target_type.as_str() {
        "node" => snapshot
            .nodes
            .iter()
            .find(|node| node.id == snapshot.inspector_target_id)
            .map(|node| PanelSelection {
                id: node.id.clone(),
                label: node.name.clone(),
                kind: "node".to_string(),
            }),
        "asset" => snapshot
            .assets
            .iter()
            .find(|asset| asset.id == snapshot.inspector_target_id)
            .map(|asset| PanelSelection {
                id: asset.id.clone(),
                label: asset.name.clone(),
                kind: "asset".to_string(),
            }),
        _ => None,
    }
}

fn presentation_surface(id: &str) -> Option<ViewportPresentationSurface> {
    let readiness = ViewportReadiness {
        readback_pending: false,
        completed_readbacks: 1,
    };
    match id {
        panels::VIEWPORT => Some(ViewportPresentationSurface::cpu_readback(
            ViewportSurfaceKind::EditorWorld,
            ViewportTextureId::new(0x1001),
            960,
            540,
            1.5,
            readiness,
            ViewportOverlayPlane::Separate,
        )),
        panels::GAME_VIEW => Some(ViewportPresentationSurface::cpu_readback(
            ViewportSurfaceKind::RuntimeGameView,
            ViewportTextureId::new(0x2001),
            1280,
            720,
            1.0,
            readiness,
            ViewportOverlayPlane::None,
        )),
        _ => None,
    }
}

fn request<const N: usize>(
    api: &str,
    arguments: [(&str, EditorHostValue); N],
) -> EditorHostRequest {
    let mut request = EditorHostRequest::new(api);
    request.arguments = arguments
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect();
    request
}

fn object(entries: impl IntoIterator<Item = (&'static str, EditorHostValue)>) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
    )
}

fn assert_success(response: &EditorHostResponse) {
    assert!(
        response.error.is_none(),
        "route failed: {:?}",
        response.error
    );
}

fn response_string(response: &EditorHostResponse) -> &str {
    assert_success(response);
    response
        .value
        .as_ref()
        .and_then(EditorHostValue::as_str)
        .expect("route must return a string")
}

fn response_object_string<'a>(response: &'a EditorHostResponse, field: &str) -> &'a str {
    assert_success(response);
    let Some(EditorHostValue::Object(fields)) = response.value.as_ref() else {
        panic!("route must return an object");
    };
    fields
        .get(field)
        .and_then(EditorHostValue::as_str)
        .unwrap_or_else(|| panic!("route object must contain string field '{field}'"))
}

const WORLD_INSPECTOR_CONSOLE_PANELS: &[&str] = &[
    panels::WORLD_HIERARCHY,
    panels::ASSET_STRUCTURE,
    panels::VIEWPORT,
    panels::ASSET_PREVIEW,
    panels::INSPECTOR,
    panels::LOG,
    panels::DEBUGGER,
    panels::TIMELINE,
    panels::ANIMATION,
];

const INSPECTOR_CONSOLE_PANELS: &[&str] = &[
    panels::ASSET_STRUCTURE,
    panels::VIEWPORT,
    panels::ASSET_PREVIEW,
    panels::INSPECTOR,
    panels::LOG,
    panels::DEBUGGER,
    panels::TIMELINE,
    panels::ANIMATION,
];

#[test]
fn binds_every_registry_descriptor_to_owned_headless_state() {
    crate::initialize_editor_registry();
    let session = EditorSession::new();
    let consumer = HeadlessPanelConsumer::new(&session.snapshot());

    assert_eq!(panels::PANELS.len(), 16);
    assert_eq!(consumer.panels.len(), panels::PANELS.len());
    assert_eq!(panels::verify_panel_bindings(consumer.bound_ids()), Ok(()));
    assert_eq!(
        PanelAvailability::all()
            .descriptor_ids()
            .collect::<Vec<_>>(),
        consumer.bound_ids().collect::<Vec<_>>()
    );

    for descriptor in panels::PANELS {
        let state = consumer.panel(descriptor.id);
        assert_eq!(state.descriptor, *descriptor);
        assert_eq!(state.refresh.as_slice(), descriptor.refresh);
    }
}

#[test]
fn registration_rejects_each_single_missing_panel() {
    crate::initialize_editor_registry();
    let session = EditorSession::new();
    let consumer = HeadlessPanelConsumer::new(&session.snapshot());

    for missing in panels::PANELS {
        let error =
            panels::verify_panel_bindings(consumer.bound_ids().filter(|id| *id != missing.id))
                .unwrap_err();
        assert_eq!(error.missing, vec![missing.id]);
        assert!(error.unknown.is_empty());
    }
}

#[test]
fn route_actions_drive_hint_scoped_panel_projections() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let mut consumer = HeadlessPanelConsumer::new(&session.snapshot());

    let new_world = consumer.dispatch(
        &mut session,
        request(
            api::WORLD_WORLD_DOCUMENT_NEW,
            [("path", "assets/worlds/headless.acacia".into())],
        ),
    );
    assert_success(&new_world.response);
    assert_eq!(
        new_world.hints,
        vec![
            EditorRefreshHint::World,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Console,
            EditorRefreshHint::History,
        ]
    );
    assert_eq!(new_world.updated, WORLD_INSPECTOR_CONSOLE_PANELS);

    let create = consumer.dispatch(
        &mut session,
        request(
            api::WORLD_WORLD_NODES_CREATE_NODE,
            [(
                "options",
                object([("name", "Draft Node".into()), ("dimension", "3d".into())]),
            )],
        ),
    );
    let node_id = response_string(&create.response).to_string();
    assert_eq!(create.updated, WORLD_INSPECTOR_CONSOLE_PANELS);
    assert!(
        consumer
            .panel(panels::WORLD_HIERARCHY)
            .projection
            .rows
            .iter()
            .any(|row| row.id == node_id && row.label == "Draft Node")
    );

    let select = consumer.dispatch(
        &mut session,
        request(api::WORLD_SELECTION_SET, [("node", node_id.clone().into())]),
    );
    assert_success(&select.response);
    assert_eq!(select.updated, WORLD_INSPECTOR_CONSOLE_PANELS);
    assert_eq!(session.snapshot().selected_node_id, node_id);

    let inspector_before_rename = consumer.panel(panels::INSPECTOR).projection.clone();
    let rename = consumer.dispatch(
        &mut session,
        request(
            api::WORLD_WORLD_NODES_RENAME,
            [
                ("node", node_id.clone().into()),
                ("name", "Final Node".into()),
            ],
        ),
    );
    assert_success(&rename.response);
    assert_eq!(rename.updated, WORLD_INSPECTOR_CONSOLE_PANELS);
    assert!(
        consumer
            .panel(panels::WORLD_HIERARCHY)
            .projection
            .rows
            .iter()
            .any(|row| row.id == node_id && row.label == "Final Node")
    );
    let inspector = &consumer.panel(panels::INSPECTOR).projection;
    assert_ne!(inspector, &inspector_before_rename);
    assert_eq!(inspector.selection.as_ref().unwrap().id, node_id);
    assert_eq!(inspector.selection.as_ref().unwrap().label, "Final Node");
    assert_eq!(inspector.selection.as_ref().unwrap().kind, "node");

    let verify = consumer.dispatch(
        &mut session,
        request(api::WORLD_WORLD_NODES_GET_NODE, [("node", node_id.into())]),
    );
    assert!(verify.hints.is_empty());
    assert!(verify.updated.is_empty());
    assert_eq!(
        response_object_string(&verify.response, "name"),
        "Final Node"
    );

    let log_rows_before = consumer.panel(panels::LOG).projection.rows.len();
    let hierarchy_updates_before = consumer.panel(panels::WORLD_HIERARCHY).hint_updates;
    let failed_rename = session.rename_node("missing-node", "Never Applied");
    assert_eq!(failed_rename.status, EditorCommandStatus::Failed);
    assert_eq!(
        failed_rename.refresh_hints,
        vec![EditorRefreshHint::Console, EditorRefreshHint::Inspector]
    );
    let failed_updates = consumer.sync_hints(&session.snapshot(), &failed_rename.refresh_hints);
    assert_eq!(failed_updates, INSPECTOR_CONSOLE_PANELS);
    assert_eq!(
        consumer.panel(panels::WORLD_HIERARCHY).hint_updates,
        hierarchy_updates_before
    );
    let log = consumer.panel(panels::LOG);
    assert!(log.projection.rows.len() > log_rows_before);
    assert!(
        log.projection
            .rows
            .iter()
            .any(|row| row.label.contains("Rename failed"))
    );

    for id in [panels::GAME_VIEW, panels::GRAPH, panels::PROFILER] {
        let state = consumer.panel(id);
        assert!(state.refresh.is_empty());
        assert_eq!(state.hint_updates, 0);
    }
}

#[test]
fn presentation_panels_hold_both_public_surface_kinds() {
    crate::initialize_editor_registry();
    let session = EditorSession::new();
    let consumer = HeadlessPanelConsumer::new(&session.snapshot());

    let editor = consumer
        .panel(panels::VIEWPORT)
        .presentation_surface
        .expect("viewport must carry an editor-world surface");
    assert_eq!(editor.kind, ViewportSurfaceKind::EditorWorld);
    assert_eq!(editor.source_texture_id.get(), 0x1001);
    assert_eq!(editor.overlay_plane, ViewportOverlayPlane::Separate);
    assert_eq!(editor.payload_route, ViewportPayloadRoute::CpuReadbackFrame);
    assert_eq!(editor.tight_bytes_per_row(), 960 * 4);
    assert_eq!(
        consumer.panel(panels::VIEWPORT).projection.status,
        "No world loaded."
    );

    let runtime = consumer
        .panel(panels::GAME_VIEW)
        .presentation_surface
        .expect("game view must carry a runtime surface");
    assert_eq!(runtime.kind, ViewportSurfaceKind::RuntimeGameView);
    assert_eq!(runtime.source_texture_id.get(), 0x2001);
    assert_eq!(runtime.overlay_plane, ViewportOverlayPlane::None);
    assert_eq!(
        runtime.payload_route,
        ViewportPayloadRoute::CpuReadbackFrame
    );
    assert_eq!(runtime.tight_bytes_per_row(), 1280 * 4);

    assert_eq!(
        consumer
            .panels
            .values()
            .filter(|state| state.presentation_surface.is_some())
            .count(),
        2
    );
}
