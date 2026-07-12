use std::collections::{BTreeMap, BTreeSet};

use crate::{GraphViewAsset, GraphViewElementId};

const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 32.0;
const MAX_TELEMETRY_TEXT_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphViewExecutionStatus {
    Idle,
    Queued,
    Running,
    Paused,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphViewDiagnosticSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphViewRuntimeDiagnostic {
    severity: GraphViewDiagnosticSeverity,
    message: String,
}

impl GraphViewRuntimeDiagnostic {
    pub fn new(
        severity: GraphViewDiagnosticSeverity,
        message: impl Into<String>,
    ) -> Result<Self, GraphViewStateError> {
        let message = message.into();
        validate_text("diagnostic", &message)?;
        Ok(Self { severity, message })
    }

    pub const fn severity(&self) -> GraphViewDiagnosticSeverity {
        self.severity
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Transient runtime data keyed by immutable baked element IDs.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewTelemetry {
    status: GraphViewExecutionStatus,
    progress: Option<f32>,
    activity: Option<f32>,
    value_preview: Option<String>,
    diagnostic: Option<GraphViewRuntimeDiagnostic>,
    accent_color: Option<[f32; 4]>,
}

impl GraphViewTelemetry {
    pub const fn new(status: GraphViewExecutionStatus) -> Self {
        Self {
            status,
            progress: None,
            activity: None,
            value_preview: None,
            diagnostic: None,
            accent_color: None,
        }
    }

    pub fn with_progress(mut self, progress: f32) -> Result<Self, GraphViewStateError> {
        validate_unit_interval("progress", progress)?;
        self.progress = Some(progress);
        Ok(self)
    }

    /// Animation intensity in the inclusive `0..=1` range.
    pub fn with_activity(mut self, activity: f32) -> Result<Self, GraphViewStateError> {
        validate_unit_interval("activity", activity)?;
        self.activity = Some(activity);
        Ok(self)
    }

    pub fn with_value_preview(
        mut self,
        value_preview: impl Into<String>,
    ) -> Result<Self, GraphViewStateError> {
        let value_preview = value_preview.into();
        validate_text("value preview", &value_preview)?;
        self.value_preview = Some(value_preview);
        Ok(self)
    }

    pub fn with_diagnostic(mut self, diagnostic: GraphViewRuntimeDiagnostic) -> Self {
        self.diagnostic = Some(diagnostic);
        self
    }

    pub fn with_accent_color(
        mut self,
        accent_color: [f32; 4],
    ) -> Result<Self, GraphViewStateError> {
        if !accent_color.iter().all(|component| component.is_finite()) {
            return Err(GraphViewStateError::InvalidColor);
        }
        self.accent_color = Some(accent_color);
        Ok(self)
    }

    pub const fn status(&self) -> GraphViewExecutionStatus {
        self.status
    }

    pub const fn progress(&self) -> Option<f32> {
        self.progress
    }

    pub const fn activity(&self) -> Option<f32> {
        self.activity
    }

    pub fn value_preview(&self) -> Option<&str> {
        self.value_preview.as_deref()
    }

    pub fn diagnostic(&self) -> Option<&GraphViewRuntimeDiagnostic> {
        self.diagnostic.as_ref()
    }

    pub const fn accent_color(&self) -> Option<[f32; 4]> {
        self.accent_color
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphViewSelectionMode {
    Replace,
    Add,
    Toggle,
}

/// Presentation-only state. It cannot alter the asset's nodes, ports, or edges.
#[derive(Debug, Clone)]
pub struct GraphViewState {
    pan: [f32; 2],
    zoom: f32,
    hovered: Option<GraphViewElementId>,
    selection: BTreeSet<GraphViewElementId>,
    telemetry: BTreeMap<GraphViewElementId, GraphViewTelemetry>,
}

impl Default for GraphViewState {
    fn default() -> Self {
        Self {
            pan: [0.0, 0.0],
            zoom: 1.0,
            hovered: None,
            selection: BTreeSet::new(),
            telemetry: BTreeMap::new(),
        }
    }
}

impl GraphViewState {
    pub const fn pan(&self) -> [f32; 2] {
        self.pan
    }

    pub fn set_pan(&mut self, pan: [f32; 2]) -> Result<(), GraphViewStateError> {
        if !pan.iter().all(|component| component.is_finite()) {
            return Err(GraphViewStateError::InvalidPan);
        }
        self.pan = pan;
        Ok(())
    }

    pub const fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn set_zoom(&mut self, zoom: f32) -> Result<(), GraphViewStateError> {
        if !zoom.is_finite() || !(MIN_ZOOM..=MAX_ZOOM).contains(&zoom) {
            return Err(GraphViewStateError::InvalidZoom {
                actual: zoom,
                minimum: MIN_ZOOM,
                maximum: MAX_ZOOM,
            });
        }
        self.zoom = zoom;
        Ok(())
    }

    pub const fn hovered(&self) -> Option<GraphViewElementId> {
        self.hovered
    }

    pub fn set_hovered(
        &mut self,
        asset: &GraphViewAsset,
        hovered: Option<GraphViewElementId>,
    ) -> Result<(), GraphViewStateError> {
        if let Some(element) = hovered {
            require_element(asset, element)?;
        }
        self.hovered = hovered;
        Ok(())
    }

    pub fn selection(&self) -> impl ExactSizeIterator<Item = GraphViewElementId> + '_ {
        self.selection.iter().copied()
    }

    pub fn select(
        &mut self,
        asset: &GraphViewAsset,
        element: GraphViewElementId,
        mode: GraphViewSelectionMode,
    ) -> Result<bool, GraphViewStateError> {
        require_element(asset, element)?;
        let changed = match mode {
            GraphViewSelectionMode::Replace => {
                let changed = self.selection.len() != 1 || !self.selection.contains(&element);
                self.selection.clear();
                self.selection.insert(element);
                changed
            }
            GraphViewSelectionMode::Add => self.selection.insert(element),
            GraphViewSelectionMode::Toggle => {
                if self.selection.remove(&element) {
                    true
                } else {
                    self.selection.insert(element)
                }
            }
        };
        Ok(changed)
    }

    pub fn replace_selection(
        &mut self,
        asset: &GraphViewAsset,
        selection: impl IntoIterator<Item = GraphViewElementId>,
    ) -> Result<(), GraphViewStateError> {
        let selection = selection.into_iter().collect::<BTreeSet<_>>();
        for element in &selection {
            require_element(asset, *element)?;
        }
        self.selection = selection;
        Ok(())
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    pub fn telemetry(&self, element: GraphViewElementId) -> Option<&GraphViewTelemetry> {
        self.telemetry.get(&element)
    }

    pub fn telemetry_entries(
        &self,
    ) -> impl ExactSizeIterator<Item = (GraphViewElementId, &GraphViewTelemetry)> + '_ {
        self.telemetry
            .iter()
            .map(|(element, telemetry)| (*element, telemetry))
    }

    pub fn set_telemetry(
        &mut self,
        asset: &GraphViewAsset,
        element: GraphViewElementId,
        telemetry: GraphViewTelemetry,
    ) -> Result<Option<GraphViewTelemetry>, GraphViewStateError> {
        require_element(asset, element)?;
        Ok(self.telemetry.insert(element, telemetry))
    }

    pub fn clear_telemetry(&mut self, element: GraphViewElementId) -> Option<GraphViewTelemetry> {
        self.telemetry.remove(&element)
    }

    pub fn clear_all_telemetry(&mut self) {
        self.telemetry.clear();
    }

    /// Drop transient IDs that no longer exist after an asset hot reload.
    pub fn retain_for_asset(&mut self, asset: &GraphViewAsset) {
        self.selection.retain(|element| asset.contains(*element));
        self.telemetry.retain(|element, _| asset.contains(*element));
        if self.hovered.is_some_and(|element| !asset.contains(element)) {
            self.hovered = None;
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum GraphViewStateError {
    #[error("GraphView element {0:?} does not exist in the loaded asset")]
    UnknownElement(GraphViewElementId),
    #[error("GraphView pan must contain finite values")]
    InvalidPan,
    #[error("GraphView zoom {actual} is outside the finite range {minimum}..={maximum}")]
    InvalidZoom {
        actual: f32,
        minimum: f32,
        maximum: f32,
    },
    #[error("GraphView telemetry {field} must be finite and in 0..=1, got {actual}")]
    InvalidUnitInterval { field: &'static str, actual: f32 },
    #[error("GraphView telemetry color must contain finite values")]
    InvalidColor,
    #[error("GraphView telemetry {field} is {actual} bytes; maximum is {maximum}")]
    TextTooLong {
        field: &'static str,
        actual: usize,
        maximum: usize,
    },
}

fn require_element(
    asset: &GraphViewAsset,
    element: GraphViewElementId,
) -> Result<(), GraphViewStateError> {
    if asset.contains(element) {
        Ok(())
    } else {
        Err(GraphViewStateError::UnknownElement(element))
    }
}

fn validate_unit_interval(field: &'static str, value: f32) -> Result<(), GraphViewStateError> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(())
    } else {
        Err(GraphViewStateError::InvalidUnitInterval {
            field,
            actual: value,
        })
    }
}

fn validate_text(field: &'static str, value: &str) -> Result<(), GraphViewStateError> {
    if value.len() <= MAX_TELEMETRY_TEXT_BYTES {
        Ok(())
    } else {
        Err(GraphViewStateError::TextTooLong {
            field,
            actual: value.len(),
            maximum: MAX_TELEMETRY_TEXT_BYTES,
        })
    }
}
