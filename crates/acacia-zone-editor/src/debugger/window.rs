//! Dockable `Zone Query Debugger` window and structured view model.

use std::path::Path;
use std::sync::Mutex;

use acacia_editor_protocol::routes::api::{
    EDITOR_APPLICATION_PLAY_INSPECT, EDITOR_APPLICATION_PLAY_INSPECTION_SESSION,
};
use acacia_editor_rs::ui::presentation::{UiCollectionField, UiCollectionKey, UiCollectionRecord};
use acacia_editor_rs::{
    EditorContext, EditorGui, EditorWindow, EditorWindowError, EditorWindows, WindowHandle, editor_window,
};
use acacia_zone::ZoneLayerMask;
use serde_json::json;

use crate::layers::ZoneLayerCatalog;

use super::report::{ZONE_INSPECTION_DOMAIN, ZoneDebugDimension, ZoneDebugQueryRequest, ZoneQueryDebugReport};

const DOCUMENT: &str = "package://acacia-core/zone/debugger.html";
const SUMMARY_ID: &str = "zone-debugger-summary";
const LAYERS_ID: &str = "zone-debugger-layers";
const TYPES_COLLECTION: &str = "zone-debugger-types";
const SOURCES_COLLECTION: &str = "zone-debugger-sources";

acacia_editor_rs::package_asset!("zone/debugger.html");

/// Display view model summarizing a [`ZoneQueryDebugReport`] with layer names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZoneQueryDebuggerModel {
    pub summary: String,
    pub layer_summary: String,
    pub type_rows: Vec<(String, String, String)>,
    pub source_rows: Vec<(String, String)>,
}

impl ZoneQueryDebuggerModel {
    /// Converts a resolved [`ZoneQueryDebugReport`] into structured debugger rows.
    pub fn from_report(report: &ZoneQueryDebugReport, project_dir: Option<&Path>) -> Self {
        let catalog = ZoneLayerCatalog::load(project_dir);
        let mode_label = match report.source_kind {
            super::report::ZoneDebugSourceKind::RuntimePlay => "Play (Runtime)",
            super::report::ZoneDebugSourceKind::SessionFallback => "Session (Authoring)",
        };
        let dim_label = match report.dimension {
            ZoneDebugDimension::TwoD => "2D",
            ZoneDebugDimension::ThreeD => "3D",
        };
        let summary = format!(
            "{mode_label} | {dim_label} | pt=[{:.2}, {:.2}, {:.2}] | snap_rev={} | schemas={} (rev {:x})",
            report.point[0],
            report.point[1],
            report.point[2],
            report.active_snapshot_revision,
            report.schema_count,
            report.schema_revision
        );
        let layer_summary = catalog.format_mask(ZoneLayerMask::new(report.layers));

        let mut type_rows = Vec::new();
        let mut source_rows = Vec::new();
        for ty in &report.types {
            let final_fields = ty
                .resolved_fields
                .iter()
                .map(|f| format!("{}={}{}", f.name, f.value_display, if f.overrides { "*" } else { "" }))
                .collect::<Vec<_>>()
                .join(", ");
            let base_fields = ty
                .base_fields
                .iter()
                .map(|f| format!("{}={}", f.name, f.value_display))
                .collect::<Vec<_>>()
                .join(", ");
            type_rows.push((
                format!("{} ({:?})", ty.type_name, ty.resolve_mode),
                base_fields,
                final_fields,
            ));

            for c in &ty.contributions {
                let kind = if c.is_global { "global" } else { "local" };
                source_rows.push((
                    format!("{} -> {} ({})", ty.type_name, c.source_name, c.profile_id),
                    format!(
                        "prio={} {kind} factor={:.3} weight={:.3} layer={} eligible={}",
                        c.priority, c.factor, c.resolved_weight, c.layer_matched, c.type_eligible
                    ),
                ));
            }
        }

        Self {
            summary,
            layer_summary,
            type_rows,
            source_rows,
        }
    }
}

static PENDING_QUERY_REQUEST: Mutex<Option<ZoneDebugQueryRequest>> = Mutex::new(None);

/// Interactive window displaying live Play or Session fallback zone query results.
#[derive(Default)]
pub struct ZoneQueryDebuggerWindow {
    gui: Option<EditorGui<Self>>,
    request: ZoneDebugQueryRequest,
}

#[editor_window(
    id = "acacia.zone.query_debugger",
    title = "Zone Query Debugger",
    category = "Zone",
    dock = "Right"
)]
impl EditorWindow for ZoneQueryDebuggerWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        self.take_pending_query();
        gui.load(DOCUMENT)?;
        let _ = gui.on_action("zone-debugger-refresh", |window, _, _| window.refresh());
        self.refresh()
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.take_pending_query();
        self.refresh()
    }

    fn on_project_changed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.refresh()
    }
}

/// Failure opening the Zone Query Debugger window.
#[derive(Debug, thiserror::Error)]
pub enum ZoneDebuggerWindowError {
    #[error(transparent)]
    OpenWindow(#[from] EditorWindowError),
}

impl ZoneQueryDebuggerWindow {
    /// Opens or focuses the debugger window pre-populated with a specific query.
    pub fn open_for_query(request: ZoneDebugQueryRequest) -> Result<WindowHandle, ZoneDebuggerWindowError> {
        if let Ok(mut pending) = PENDING_QUERY_REQUEST.lock() {
            *pending = Some(request);
        }
        EditorWindows::open::<Self>().map_err(ZoneDebuggerWindowError::OpenWindow)
    }

    fn take_pending_query(&mut self) {
        if let Ok(mut pending) = PENDING_QUERY_REQUEST.lock()
            && let Some(request) = pending.take()
        {
            self.request = request;
        }
    }

    fn refresh(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(gui) = &self.gui else {
            return Ok(());
        };
        let Ok(context) = EditorContext::current() else {
            return Ok(());
        };
        let project_dir = context.project_root().map(Path::to_path_buf);
        let query_bytes = if self.request == ZoneDebugQueryRequest::default() {
            Vec::new()
        } else {
            serde_json::to_vec(&self.request).unwrap_or_default()
        };
        let session_reply = context
            .invoke(EDITOR_APPLICATION_PLAY_INSPECTION_SESSION, json!({}))
            .ok();
        let session_id = session_reply
            .as_ref()
            .and_then(|v| v.get("session"))
            .and_then(serde_json::Value::as_str);

        let model = match session_id {
            Some(session) => {
                let query_b64 = encode_base64(&query_bytes);
                match context.invoke(
                    EDITOR_APPLICATION_PLAY_INSPECT,
                    json!({
                        "session": session,
                        "domain": ZONE_INSPECTION_DOMAIN,
                        "query": query_b64,
                    }),
                ) {
                    Ok(value) => parse_inspection_report(&value)
                        .map(|report| ZoneQueryDebuggerModel::from_report(&report, project_dir.as_deref()))
                        .unwrap_or_else(|| ZoneQueryDebuggerModel {
                            summary: "No live Zone inspection report available.".into(),
                            ..ZoneQueryDebuggerModel::default()
                        }),
                    Err(err) => ZoneQueryDebuggerModel {
                        summary: format!("Zone Play inspection error: {err}"),
                        ..ZoneQueryDebuggerModel::default()
                    },
                }
            }
            None => ZoneQueryDebuggerModel {
                summary: "Not playing — use Session fallback evaluation or enter Play mode.".into(),
                ..ZoneQueryDebuggerModel::default()
            },
        };

        let Some(presentation) = gui.presentation()? else {
            return Ok(());
        };
        if let Some(el) = presentation.find_element(SUMMARY_ID)? {
            presentation.set_text(el, &model.summary)?;
        }
        if let Some(el) = presentation.find_element(LAYERS_ID)? {
            presentation.set_text(el, &model.layer_summary)?;
        }
        let type_records: Vec<UiCollectionRecord> = model
            .type_rows
            .iter()
            .enumerate()
            .map(|(i, (title, base, resolved))| {
                UiCollectionRecord::new(
                    UiCollectionKey::Integer(i as i64),
                    vec![
                        UiCollectionField::new("name", title.as_str()),
                        UiCollectionField::new("base", base.as_str()),
                        UiCollectionField::new("resolved", resolved.as_str()),
                    ],
                )
            })
            .collect();
        presentation.replace_collection(TYPES_COLLECTION, &type_records)?;

        let source_records: Vec<UiCollectionRecord> = model
            .source_rows
            .iter()
            .enumerate()
            .map(|(i, (label, detail))| {
                UiCollectionRecord::new(
                    UiCollectionKey::Integer(i as i64),
                    vec![
                        UiCollectionField::new("name", label.as_str()),
                        UiCollectionField::new("detail", detail.as_str()),
                    ],
                )
            })
            .collect();
        presentation.replace_collection(SOURCES_COLLECTION, &source_records)?;
        Ok(())
    }
}

fn parse_inspection_report(value: &serde_json::Value) -> Option<ZoneQueryDebugReport> {
    if value.get("status").and_then(serde_json::Value::as_str) != Some("ok") {
        return None;
    }
    let records = value.get("records")?.as_array()?;
    let first = records.first()?;
    let payload = first.get("payload")?;
    if let Some(text) = payload.as_str() {
        let raw = decode_base64(text)?;
        return serde_json::from_slice(&raw).ok();
    }
    if let Some(bytes) = payload.as_array() {
        let raw: Vec<u8> = bytes.iter().filter_map(|v| v.as_u64().map(|n| n as u8)).collect();
        return serde_json::from_slice(&raw).ok();
    }
    serde_json::from_value(payload.clone()).ok()
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(c - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        let c = if chunk[2] == b'=' { 0 } else { val(chunk[2])? };
        let d = if chunk[3] == b'=' { 0 } else { val(chunk[3])? };
        let n = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((n >> 16) & 0xff) as u8);
        if chunk[2] != b'=' {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if chunk[3] != b'=' {
            out.push((n & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "../tests/debugger_window.rs"]
mod tests;
