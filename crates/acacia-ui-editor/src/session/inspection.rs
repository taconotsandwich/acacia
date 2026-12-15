//! Editor session inspection helpers for the `"acacia.ui"` Play inspection
//! provider, communicating strictly through `EditorSession::inspect_play`.

use acacia_editor::session::EditorSession;
use acacia_inspection::{InspectionRequest, InspectionUnavailable, PlaySessionId};
use acacia_ui_mount::inspection::{
    UI_INSPECTION_DOMAIN, UICanvasInspection, UIElementInspection, UIElementStyleDetail, UIInspectionQuery,
    UIStyleInspectionMode, decode_ui_canvas, encode_ui_query,
};
use uuid::Uuid;

/// Decoded live UI snapshot received over [`EditorSession::inspect_play`].
#[derive(Clone, Debug, PartialEq)]
pub struct UIPlayInspectionSnapshot {
    pub session: PlaySessionId,
    pub frame: u64,
    pub canvases: Vec<UICanvasInspection>,
}

/// Editor capability trait exposing Play-mode UI inspection via `InspectionTransport`.
pub trait UIInspecting {
    /// Active Play session identifier eligible for live UI inspection, if any.
    fn ui_inspection_session(&self) -> Option<PlaySessionId>;

    /// Inspect mounted UI canvases in the active Play session over `InspectionTransport`.
    fn inspect_ui_play(&mut self, query: &UIInspectionQuery)
    -> Result<UIPlayInspectionSnapshot, InspectionUnavailable>;
}

impl UIInspecting for EditorSession {
    fn ui_inspection_session(&self) -> Option<PlaySessionId> {
        self.active_inspection_session()
    }

    fn inspect_ui_play(
        &mut self,
        query: &UIInspectionQuery,
    ) -> Result<UIPlayInspectionSnapshot, InspectionUnavailable> {
        let Some(session) = self.active_inspection_session() else {
            return Err(InspectionUnavailable::NoSession);
        };
        let encoded = encode_ui_query(query).map_err(|error| InspectionUnavailable::ProviderFailed {
            domain: UI_INSPECTION_DOMAIN.to_owned(),
            detail: error.to_string(),
        })?;
        let snapshot = self.inspect_active(InspectionRequest {
            session,
            domain: UI_INSPECTION_DOMAIN.to_owned(),
            query: encoded,
        })?;
        let canvases = snapshot
            .records
            .iter()
            .map(|record| decode_ui_canvas(&record.payload))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| InspectionUnavailable::ProviderFailed {
                domain: UI_INSPECTION_DOMAIN.to_owned(),
                detail: error.to_string(),
            })?;
        Ok(UIPlayInspectionSnapshot {
            session: snapshot.session,
            frame: snapshot.frame,
            canvases,
        })
    }
}

/// Stateful client session driving live UI debugger queries and selection across frames.
#[derive(Clone, Debug, Default)]
pub struct UIInspectionSession {
    active_session: Option<PlaySessionId>,
    query: UIInspectionQuery,
    latest: Option<UIPlayInspectionSnapshot>,
    unavailable: Option<InspectionUnavailable>,
}

impl UIInspectionSession {
    /// Creates a new idle [`UIInspectionSession`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Current query parameters used on refresh.
    pub fn query(&self) -> &UIInspectionQuery {
        &self.query
    }

    /// Selects a mounted canvas UUID to focus, clearing stale element selection if changed.
    pub fn select_canvas(&mut self, canvas: Option<Uuid>) {
        if self.query.canvas_entity != canvas {
            self.query.canvas_entity = canvas;
            self.query.selected_node = None;
            self.query.selected_element_id = None;
        }
    }

    /// Selects an element node index and/or authored element id for detailed style inspection.
    pub fn select_element(&mut self, node_index: Option<u32>, element_id: Option<String>) {
        self.query.selected_node = node_index;
        self.query.selected_element_id = element_id;
    }

    /// Updates how computed styles are retrieved per element.
    pub fn set_style_mode(&mut self, mode: UIStyleInspectionMode) {
        self.query.style_mode = mode;
    }

    /// Updates the optional CSS property substring filter.
    pub fn set_style_filter(&mut self, filter: Option<String>) {
        self.query.style_property_filter = filter.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    }

    /// Toggles whether hidden/`display: none` elements are included.
    pub fn set_include_hidden(&mut self, include_hidden: bool) {
        self.query.include_hidden = include_hidden;
    }

    /// Clears cached Play session snapshots and selections.
    pub fn clear(&mut self) {
        self.active_session = None;
        self.latest = None;
        self.unavailable = None;
        self.query.canvas_entity = None;
        self.query.selected_node = None;
        self.query.selected_element_id = None;
    }

    /// Refreshes the cached live UI snapshot from `editor` over `InspectionTransport`.
    pub fn refresh(
        &mut self,
        editor: &mut impl UIInspecting,
    ) -> Result<&UIPlayInspectionSnapshot, &InspectionUnavailable> {
        let Some(current) = editor.ui_inspection_session() else {
            self.clear();
            self.unavailable = Some(InspectionUnavailable::NoSession);
            return Err(self.unavailable.as_ref().expect("set unavailable"));
        };
        if self.active_session != Some(current) {
            let switched_sessions = self.active_session.is_some();
            self.active_session = Some(current);
            self.latest = None;
            if switched_sessions {
                self.query.canvas_entity = None;
                self.query.selected_node = None;
                self.query.selected_element_id = None;
            }
        }

        match editor.inspect_ui_play(&self.query) {
            Ok(snapshot) => {
                if let Some(selected_canvas) = self.query.canvas_entity
                    && !snapshot
                        .canvases
                        .iter()
                        .any(|canvas| canvas.canvas_entity == selected_canvas)
                {
                    self.query.canvas_entity = None;
                    self.query.selected_node = None;
                    self.query.selected_element_id = None;
                }
                self.unavailable = None;
                self.latest = Some(snapshot);
                Ok(self.latest.as_ref().expect("stored snapshot"))
            }
            Err(err) => {
                if matches!(
                    err,
                    InspectionUnavailable::NoSession
                        | InspectionUnavailable::SessionEnded { .. }
                        | InspectionUnavailable::StaleSession { .. }
                ) {
                    self.latest = None;
                    if matches!(err, InspectionUnavailable::NoSession) {
                        self.active_session = None;
                    }
                }
                self.unavailable = Some(err);
                Err(self.unavailable.as_ref().expect("stored unavailable"))
            }
        }
    }

    /// Returns the active [`PlaySessionId`], if any.
    pub fn active_session(&self) -> Option<PlaySessionId> {
        self.active_session
    }

    /// Returns the latest snapshot captured by [`Self::refresh`].
    pub fn latest(&self) -> Option<&UIPlayInspectionSnapshot> {
        self.latest.as_ref()
    }

    /// Returns the latest unavailability reason if the last refresh failed.
    pub fn unavailable(&self) -> Option<&InspectionUnavailable> {
        self.unavailable.as_ref()
    }

    /// Returns the selected canvas (or the first mounted canvas when none is chosen).
    pub fn active_canvas(&self) -> Option<&UICanvasInspection> {
        let snapshot = self.latest.as_ref()?;
        if let Some(selected) = self.query.canvas_entity {
            snapshot.canvases.iter().find(|canvas| canvas.canvas_entity == selected)
        } else {
            snapshot.canvases.first()
        }
    }

    /// Returns the selected element within [`Self::active_canvas`].
    pub fn selected_element(&self) -> Option<&UIElementInspection> {
        let canvas = self.active_canvas()?;
        if let Some(node) = self.query.selected_node {
            return canvas.elements.iter().find(|el| el.node_index == node);
        }
        let target = self.query.selected_element_id.as_deref()?;
        canvas
            .elements
            .iter()
            .find(|el| el.authored_id.as_deref() == Some(target) || el.id_attr.as_deref() == Some(target))
    }

    /// Returns full computed style details when available on the active canvas.
    pub fn selected_styles(&self) -> Option<&UIElementStyleDetail> {
        self.active_canvas()?.selected_computed_styles.as_ref()
    }
}
