//! Stateful UI Live Debugger view model consuming `"acacia.ui"` snapshots
//! strictly over the generic Play inspection routes (`InspectionTransport`).

use acacia_ui_mount::inspection::{
    UI_INSPECTION_DOMAIN, UICanvasInspection, UIComputedStyleEntry, UIElementInspection, UIInspectionCodecError,
    UIInspectionQuery, UIStyleInspectionMode, decode_ui_canvas, encode_ui_query,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use uuid::Uuid;

use acacia_editor_protocol::routes::api::{
    EDITOR_APPLICATION_PLAY_INSPECT as PLAY_INSPECT,
    EDITOR_APPLICATION_PLAY_INSPECTION_SESSION as PLAY_INSPECTION_SESSION,
};

/// Failure refreshing the UI Live Debugger model from Play inspection routes.
#[derive(Debug, thiserror::Error)]
pub enum LiveDebuggerError {
    #[error("{source}")]
    Route {
        api: &'static str,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("{0}")]
    EncodeQuery(#[source] UIInspectionCodecError),
    #[error("Play inspection response missing records array")]
    MissingRecords,
    #[error("UI inspection record missing base64 payload")]
    MissingPayload,
    #[error("decode UI inspection base64 payload: {0}")]
    DecodePayload(#[source] base64::DecodeError),
    #[error("{0}")]
    DecodeCanvas(#[source] UIInspectionCodecError),
}

/// Route callback matching `EditorContext::invoke` and test dispatchers.
pub type DebuggerRoutes<'a> = &'a dyn Fn(&str, Value) -> Result<Value, Box<dyn std::error::Error + Send + Sync>>;

/// One rendered row in the live UI DOM element tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UILiveTreeRow {
    pub node_index: u32,
    pub depth: u32,
    pub label: String,
    pub flags: String,
    pub selected: bool,
    pub hidden: bool,
}

/// One rendered row in the computed styles list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UILiveStyleRow {
    pub property: String,
    pub value: String,
    pub non_initial: bool,
    pub inherited: bool,
}

/// Summary details formatted for the currently selected element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UISelectedElementView {
    pub title: String,
    pub layout_rect: String,
    pub content_rect: String,
    pub clip_rect: String,
    pub flags: String,
    pub text_preview: String,
}

/// Live UI debugger state machine driving tree selection, canvas switching, and
/// computed style queries strictly over `InspectionTransport`.
#[derive(Clone, Debug)]
pub struct UILiveDebuggerModel {
    session: Option<String>,
    frame: Option<u64>,
    status: String,
    canvases: Vec<UICanvasInspection>,
    selected_canvas: Option<Uuid>,
    selected_node: Option<u32>,
    include_hidden: bool,
    show_initial_styles: bool,
    style_filter: String,
    tree_rows: Vec<UILiveTreeRow>,
    selected_view: UISelectedElementView,
    style_rows: Vec<UILiveStyleRow>,
}

impl Default for UILiveDebuggerModel {
    fn default() -> Self {
        Self {
            session: None,
            frame: None,
            status: "Not playing — enter Play mode to inspect live UI".to_string(),
            canvases: Vec::new(),
            selected_canvas: None,
            selected_node: None,
            include_hidden: true,
            show_initial_styles: false,
            style_filter: String::new(),
            tree_rows: Vec::new(),
            selected_view: UISelectedElementView::default(),
            style_rows: Vec::new(),
        }
    }
}

impl UILiveDebuggerModel {
    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    pub fn frame(&self) -> Option<u64> {
        self.frame
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    pub fn canvases(&self) -> &[UICanvasInspection] {
        &self.canvases
    }

    pub fn tree_rows(&self) -> &[UILiveTreeRow] {
        &self.tree_rows
    }

    pub fn style_rows(&self) -> &[UILiveStyleRow] {
        &self.style_rows
    }

    pub fn selected_view(&self) -> &UISelectedElementView {
        &self.selected_view
    }

    pub fn selected_canvas(&self) -> Option<&UICanvasInspection> {
        if let Some(id) = self.selected_canvas
            && let Some(canvas) = self.canvases.iter().find(|c| c.canvas_entity == id)
        {
            return Some(canvas);
        }
        self.canvases.first()
    }

    pub fn selected_node(&self) -> Option<u32> {
        self.selected_node
    }

    pub fn include_hidden(&self) -> bool {
        self.include_hidden
    }

    pub fn show_initial_styles(&self) -> bool {
        self.show_initial_styles
    }

    pub fn style_filter(&self) -> &str {
        &self.style_filter
    }

    pub fn select_canvas(&mut self, canvas: Option<Uuid>) {
        if self.selected_canvas != canvas {
            self.selected_canvas = canvas;
            self.selected_node = None;
            self.rebuild_views();
        }
    }

    pub fn cycle_canvas(&mut self) {
        if self.canvases.is_empty() {
            return;
        }
        let next = match self
            .selected_canvas()
            .and_then(|cur| self.canvases.iter().position(|c| c.canvas_entity == cur.canvas_entity))
        {
            Some(idx) => (idx + 1) % self.canvases.len(),
            None => 0,
        };
        self.select_canvas(Some(self.canvases[next].canvas_entity));
    }

    pub fn select_node(&mut self, node_index: Option<u32>) {
        if self.selected_node != node_index {
            self.selected_node = node_index;
            self.rebuild_views();
        }
    }

    pub fn toggle_include_hidden(&mut self) {
        self.include_hidden = !self.include_hidden;
    }

    pub fn toggle_show_initial_styles(&mut self) {
        self.show_initial_styles = !self.show_initial_styles;
    }

    pub fn set_style_filter(&mut self, filter: &str) {
        self.style_filter = filter.to_string();
        self.rebuild_views();
    }

    pub fn refresh(&mut self, routes: DebuggerRoutes<'_>) -> Result<(), LiveDebuggerError> {
        let session_reply = routes(PLAY_INSPECTION_SESSION, json!({})).map_err(|source| LiveDebuggerError::Route {
            api: PLAY_INSPECTION_SESSION,
            source,
        })?;
        let current_session = session_reply.get("session").and_then(Value::as_str).map(str::to_owned);
        let Some(session_id) = current_session else {
            self.clear_session("Not playing — enter Play mode to inspect live UI");
            return Ok(());
        };

        if self.session.as_deref() != Some(session_id.as_str()) {
            self.session = Some(session_id.clone());
            self.frame = None;
            self.canvases.clear();
            self.selected_canvas = None;
            self.selected_node = None;
        }

        let query = UIInspectionQuery {
            canvas_entity: None,
            selected_node: self.selected_node,
            selected_element_id: None,
            style_mode: if self.show_initial_styles {
                UIStyleInspectionMode::All
            } else {
                UIStyleInspectionMode::NonInitial
            },
            style_property_filter: {
                let trimmed = self.style_filter.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            },
            include_hidden: self.include_hidden,
        };
        let encoded_query = STANDARD.encode(encode_ui_query(&query).map_err(LiveDebuggerError::EncodeQuery)?);
        let inspect_reply = routes(
            PLAY_INSPECT,
            json!({
                "session": session_id,
                "domain": UI_INSPECTION_DOMAIN,
                "query": encoded_query,
            }),
        )
        .map_err(|source| LiveDebuggerError::Route {
            api: PLAY_INSPECT,
            source,
        })?;

        if inspect_reply.get("status").and_then(Value::as_str) != Some("ok") {
            let reason = inspect_reply
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("unavailable");
            let detail = inspect_reply
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or("Live UI inspection unavailable.");
            if matches!(reason, "stale_session" | "session_ended" | "no_session") {
                self.canvases.clear();
                self.frame = None;
            }
            self.status = detail.to_string();
            self.rebuild_views();
            return Ok(());
        }

        let frame = inspect_reply.get("frame").and_then(Value::as_u64);
        let records = inspect_reply
            .get("records")
            .and_then(Value::as_array)
            .ok_or(LiveDebuggerError::MissingRecords)?;
        let mut canvases = Vec::with_capacity(records.len());
        for record in records {
            let payload_b64 = record
                .get("payload")
                .and_then(Value::as_str)
                .ok_or(LiveDebuggerError::MissingPayload)?;
            let bytes = STANDARD.decode(payload_b64).map_err(LiveDebuggerError::DecodePayload)?;
            canvases.push(decode_ui_canvas(&bytes).map_err(LiveDebuggerError::DecodeCanvas)?);
        }

        self.frame = frame;
        self.canvases = canvases;
        if let Some(selected_canvas) = self.selected_canvas
            && !self.canvases.iter().any(|c| c.canvas_entity == selected_canvas)
        {
            self.selected_canvas = None;
            self.selected_node = None;
        }
        if self.selected_canvas.is_none() {
            self.selected_canvas = self.canvases.first().map(|c| c.canvas_entity);
        }
        if let Some(canvas) = self.selected_canvas().cloned() {
            if self
                .selected_node
                .is_none_or(|node| !canvas.elements.iter().any(|el| el.node_index == node))
            {
                self.selected_node = canvas.elements.first().map(|el| el.node_index);
            }
        } else {
            self.selected_node = None;
        }

        self.status = match frame {
            Some(f) if self.canvases.is_empty() => format!("Play frame {f} — no mounted UI canvases"),
            Some(f) => format!("Play frame {f} — {} canvas(es)", self.canvases.len()),
            None => format!("{} canvas(es)", self.canvases.len()),
        };
        self.rebuild_views();
        Ok(())
    }

    pub fn canvas_label(&self) -> String {
        if self.canvases.is_empty() {
            return "Canvas: none".to_string();
        }
        let Some(active) = self.selected_canvas() else {
            return "Canvas: none".to_string();
        };
        let idx = self
            .canvases
            .iter()
            .position(|c| c.canvas_entity == active.canvas_entity)
            .map_or(0, |i| i + 1);
        let name = active
            .document_path
            .as_deref()
            .unwrap_or("inline document")
            .rsplit('/')
            .next()
            .unwrap_or("canvas");
        format!("Canvas {idx}/{}: {name}", self.canvases.len())
    }

    pub fn canvas_info(&self) -> String {
        let Some(canvas) = self.selected_canvas() else {
            return String::new();
        };
        let viewport = canvas
            .viewport_size
            .map_or_else(|| "unlaid".to_string(), |[w, h]| format!("{w:.0}x{h:.0}"));
        format!(
            "{:?} | win:{} | ref:{:.0}x{:.0} | viewport:{} | {} node(s)",
            canvas.render_mode,
            canvas.target_window,
            canvas.reference_resolution[0],
            canvas.reference_resolution[1],
            viewport,
            canvas.elements.len()
        )
    }

    fn clear_session(&mut self, message: &str) {
        self.session = None;
        self.frame = None;
        self.canvases.clear();
        self.selected_canvas = None;
        self.selected_node = None;
        self.status = message.to_string();
        self.rebuild_views();
    }

    fn rebuild_views(&mut self) {
        let selected_node = self.selected_node;
        let (tree_rows, selected_view, style_rows) = if let Some(canvas) = self.selected_canvas() {
            let tree_rows: Vec<UILiveTreeRow> = canvas
                .elements
                .iter()
                .map(|el| UILiveTreeRow {
                    node_index: el.node_index,
                    depth: el.depth,
                    label: format_element_label(el),
                    flags: format_element_flags(el),
                    selected: selected_node == Some(el.node_index),
                    hidden: !el.visible,
                })
                .collect();

            let selected_el = selected_node.and_then(|node| canvas.elements.iter().find(|el| el.node_index == node));
            if let Some(el) = selected_el {
                let selected_view = UISelectedElementView {
                    title: format!("{} (node #{})", format_element_label(el).trim(), el.node_index),
                    layout_rect: format!("Layout: {}", fmt_rect(el.layout_rect)),
                    content_rect: format!("Content: {}", fmt_rect(el.content_rect)),
                    clip_rect: format!("Clip: {}", fmt_rect(el.clip_rect)),
                    flags: format!(
                        "Flags: vis={} int={} focus={} hover={} press={} disabled={}",
                        el.visible, el.interactive, el.focused, el.hovered, el.pressed, el.disabled
                    ),
                    text_preview: el
                        .text_preview
                        .as_deref()
                        .map_or_else(|| "Text: (none)".to_string(), |t| format!("Text: \"{t}\"")),
                };
                let entries: &[UIComputedStyleEntry] = if let Some(detail) = &canvas.selected_computed_styles
                    && detail.node_index == el.node_index
                {
                    &detail.entries
                } else {
                    &el.computed_styles
                };
                let filter = self.style_filter.trim().to_ascii_lowercase();
                let style_rows = entries
                    .iter()
                    .filter(|entry| {
                        (self.show_initial_styles || entry.non_initial)
                            && (filter.is_empty() || entry.property.contains(&filter))
                    })
                    .map(|entry| UILiveStyleRow {
                        property: entry.property.clone(),
                        value: entry.value.clone(),
                        non_initial: entry.non_initial,
                        inherited: entry.inherited,
                    })
                    .collect();
                (tree_rows, selected_view, style_rows)
            } else {
                (tree_rows, UISelectedElementView::default(), Vec::new())
            }
        } else {
            (Vec::new(), UISelectedElementView::default(), Vec::new())
        };
        self.tree_rows = tree_rows;
        self.selected_view = selected_view;
        self.style_rows = style_rows;
    }
}

fn format_element_label(el: &UIElementInspection) -> String {
    let indent = "  ".repeat(el.depth as usize);
    let mut name = format!("{indent}<{}>", el.tag);
    if let Some(id_attr) = &el.id_attr {
        name.push_str(&format!("#{id_attr}"));
    }
    if let Some(authored) = &el.authored_id {
        name.push_str(&format!(" [{authored}]"));
    }
    if !el.classes.is_empty() {
        name.push_str(&format!(" .{}", el.classes.join(".")));
    }
    name
}

fn format_element_flags(el: &UIElementInspection) -> String {
    let mut tags = Vec::new();
    if el.display_none || !el.visible {
        tags.push("hidden");
    }
    if el.focused {
        tags.push("focus");
    }
    if el.hovered {
        tags.push("hover");
    }
    if el.pressed {
        tags.push("press");
    }
    if el.disabled {
        tags.push("disabled");
    }
    tags.join(" ")
}

fn fmt_rect(rect: Option<[f32; 4]>) -> String {
    match rect {
        Some([x, y, w, h]) => format!("x={x:.1} y={y:.1} w={w:.1} h={h:.1}"),
        None => "(none)".to_string(),
    }
}

#[cfg(test)]
#[path = "../tests/live_debugger_model.rs"]
mod tests;
