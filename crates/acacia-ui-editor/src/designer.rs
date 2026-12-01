//! Pure visual designer coordinate mapping, hit-testing, handle geometry,
//! reorder target detection, and drag-to-rewrite reduction.

pub mod drag;
#[cfg(feature = "shell")]
pub mod extract;

#[cfg(test)]
#[path = "tests/designer.rs"]
mod tests;

pub use drag::{
    DesignerCommit, DesignerController, DesignerModifiers, DesignerOverlay, DesignerPressAction, DragMode,
    compute_move_styles, compute_resize_styles,
};

/// CSS `position` relevant to visual designer drag behavior.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DesignerPosition {
    #[default]
    Static,
    Relative,
    Absolute,
}

/// Authored CSS unit carried by a length-percentage-auto property so visual
/// designer drags preserve `%` vs `px` without rounding drift.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum DesignerLength {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

impl DesignerLength {
    /// Resolve this length in canvas pixels against `container_extent_px`, or
    /// `fallback_px` when authored as `Auto`.
    pub fn resolve_px(self, container_extent_px: f32, fallback_px: f32) -> f32 {
        match self {
            Self::Auto => fallback_px,
            Self::Px(px) => px,
            Self::Percent(pct) => container_extent_px * pct / 100.0,
        }
    }

    /// Format `(current_px + delta_px)` using this length's authored unit,
    /// avoiding ugly floating-point noise while remaining drift-free.
    pub fn format_updated(self, current_px: f32, delta_px: f32, container_extent_px: f32) -> String {
        let next_px = current_px + delta_px;
        match self {
            Self::Percent(_) if container_extent_px > 0.001 => {
                let pct = ((next_px / container_extent_px) * 100.0 * 100.0).round() / 100.0;
                format!("{}%", format_clean_number(pct))
            }
            Self::Px(_) | Self::Auto | Self::Percent(_) => {
                let snapped = next_px.round();
                format!("{}px", format_clean_number(snapped))
            }
        }
    }
}

/// Format a finite number cleanly (e.g. `12`, `-4.5`, `33.33`).
pub fn format_clean_number(value: f32) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let normalized = if rounded.abs() < 0.005 { 0.0 } else { rounded };
    if (normalized - normalized.round()).abs() < 0.005 {
        format!("{}", normalized.round() as i64)
    } else {
        let s = format!("{normalized:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Mapping between the host `#asset-preview-input` viewport and the embedded
/// UI document canvas coordinate space (`0..reference[0], 0..reference[1]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageTransform {
    /// `[x, y, width, height]` of the host viewport box in logical window coords.
    pub viewport: [f32; 4],
    /// Reference layout size `[width, height]` of the designed document.
    pub reference: [f32; 2],
    /// Canvas top-left origin `[x, y]` in local host viewport coordinates.
    pub origin: [f32; 2],
    /// Effective scale mapping 1 canvas px -> `scale` host viewport px.
    pub scale: f32,
}

impl StageTransform {
    /// Compute the contained canvas stage rectangle inside `viewport_bounds` at
    /// `zoom_scale` and `pan`.
    pub fn fit(
        viewport_bounds: [f32; 4],
        reference_resolution: [f32; 2],
        zoom_scale: f32,
        pan: [f32; 2],
    ) -> Option<Self> {
        let vw = viewport_bounds[2];
        let vh = viewport_bounds[3];
        if !vw.is_finite() || !vh.is_finite() || vw <= 0.0 || vh <= 0.0 {
            return None;
        }
        let ref_w = reference_resolution[0].max(1.0);
        let ref_h = reference_resolution[1].max(1.0);
        let base_fit = (vw / ref_w).min(vh / ref_h);
        let scale = (base_fit * zoom_scale.max(0.01)).max(0.01);
        let drawn_w = ref_w * scale;
        let drawn_h = ref_h * scale;
        let origin = [(vw - drawn_w) * 0.5 + pan[0], (vh - drawn_h) * 0.5 + pan[1]];
        Some(Self {
            viewport: viewport_bounds,
            reference: [ref_w, ref_h],
            origin,
            scale,
        })
    }

    /// Rendered stage rectangle `[x, y, width, height]` in local viewport coords.
    pub fn stage_rect(self) -> [f32; 4] {
        [
            self.origin[0],
            self.origin[1],
            self.reference[0] * self.scale,
            self.reference[1] * self.scale,
        ]
    }

    /// Convert a window pointer position to local `#asset-preview-input` coords.
    pub fn window_to_host(self, window_point: [f32; 2]) -> [f32; 2] {
        [window_point[0] - self.viewport[0], window_point[1] - self.viewport[1]]
    }

    /// Convert local `#asset-preview-input` coords to canvas document coords.
    pub fn host_to_canvas(self, host_point: [f32; 2]) -> [f32; 2] {
        [
            (host_point[0] - self.origin[0]) / self.scale,
            (host_point[1] - self.origin[1]) / self.scale,
        ]
    }

    /// Convert canvas document coords to local `#asset-preview-input` coords.
    pub fn canvas_to_host(self, canvas_point: [f32; 2]) -> [f32; 2] {
        [
            self.origin[0] + canvas_point[0] * self.scale,
            self.origin[1] + canvas_point[1] * self.scale,
        ]
    }

    /// Project a canvas-space `[x, y, w, h]` rectangle into local `#asset-preview-input`
    /// coordinates for positioning selection/hover/drop overlays.
    pub fn canvas_rect_to_host(self, rect: [f32; 4]) -> [f32; 4] {
        [
            self.origin[0] + rect[0] * self.scale,
            self.origin[1] + rect[1] * self.scale,
            rect[2] * self.scale,
            rect[3] * self.scale,
        ]
    }
}

/// The eight resize handles drawn on the selection overlay box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResizeHandle {
    Nw,
    N,
    Ne,
    E,
    Se,
    S,
    Sw,
    W,
}

impl ResizeHandle {
    /// Corners precede edge midpoints so small boxes prioritize diagonal corner grabs.
    pub const ALL: [Self; 8] = [
        Self::Nw,
        Self::Ne,
        Self::Se,
        Self::Sw,
        Self::N,
        Self::E,
        Self::S,
        Self::W,
    ];

    /// Handle center position in local host viewport coordinates.
    pub fn center_in_rect(self, rect: [f32; 4]) -> [f32; 2] {
        let [x, y, w, h] = rect;
        match self {
            Self::Nw => [x, y],
            Self::N => [x + w * 0.5, y],
            Self::Ne => [x + w, y],
            Self::E => [x + w, y + h * 0.5],
            Self::Se => [x + w, y + h],
            Self::S => [x + w * 0.5, y + h],
            Self::Sw => [x, y + h],
            Self::W => [x, y + h * 0.5],
        }
    }

    /// Find the resize handle under `host_point` within `radius` host pixels.
    pub fn hit_test(selection_host_rect: [f32; 4], host_point: [f32; 2], radius: f32) -> Option<Self> {
        if selection_host_rect[2] <= 0.0 || selection_host_rect[3] <= 0.0 {
            return None;
        }
        Self::ALL.into_iter().find(|handle| {
            let [hx, hy] = handle.center_in_rect(selection_host_rect);
            (host_point[0] - hx).abs() <= radius && (host_point[1] - hy).abs() <= radius
        })
    }

    /// CSS cursor name matching this handle's resize direction.
    pub fn cursor_name(self) -> &'static str {
        match self {
            Self::Nw | Self::Se => "nwse-resize",
            Self::Ne | Self::Sw => "nesw-resize",
            Self::N | Self::S => "ns-resize",
            Self::E | Self::W => "ew-resize",
        }
    }

    pub(crate) fn affects_west(self) -> bool {
        matches!(self, Self::Nw | Self::W | Self::Sw)
    }

    pub(crate) fn affects_east(self) -> bool {
        matches!(self, Self::Ne | Self::E | Self::Se)
    }

    pub(crate) fn affects_north(self) -> bool {
        matches!(self, Self::Nw | Self::N | Self::Ne)
    }

    pub(crate) fn affects_south(self) -> bool {
        matches!(self, Self::Sw | Self::S | Self::Se)
    }
}

/// Laid-out metadata for one authored element carrying `data-acacia-id`.
#[derive(Clone, Debug, PartialEq)]
pub struct DesignerElement {
    pub id: String,
    pub parent_id: Option<String>,
    pub tag: String,
    /// Border box `[x, y, width, height]` in canvas coordinates.
    pub rect: [f32; 4],
    /// Content/padding box `[x, y, width, height]` of this element.
    pub content_rect: [f32; 4],
    /// Containing-block padding box `[x, y, width, height]` in canvas coordinates.
    pub parent_content_rect: [f32; 4],
    /// Ancestor clip intersection in canvas coordinates, if clipped.
    pub clip_rect: Option<[f32; 4]>,
    pub visible: bool,
    pub can_accept_children: bool,
    pub flex_row: bool,
    pub position: DesignerPosition,
    /// `[left, top, right, bottom]` authored inset units.
    pub insets: [DesignerLength; 4],
    /// `[width, height]` authored sizing units.
    pub size: [DesignerLength; 2],
    pub paint_order: u32,
    pub depth: u32,
}

/// Drop target relation when reordering or reparenting via canvas drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesignerDropPosition {
    Before,
    After,
    Into,
}

/// Reorder/reparent candidate computed during a drag gesture.
#[derive(Clone, Debug, PartialEq)]
pub struct ReorderDropTarget {
    pub target_id: String,
    pub position: DesignerDropPosition,
    /// Canvas-space rectangle for displaying the drop guide overlay.
    pub indicator_rect: [f32; 4],
}

pub fn rect_contains(rect: [f32; 4], point: [f32; 2]) -> bool {
    rect[2] >= 0.0
        && rect[3] >= 0.0
        && point[0] >= rect[0]
        && point[0] <= rect[0] + rect[2]
        && point[1] >= rect[1]
        && point[1] <= rect[1] + rect[3]
}

pub fn intersect_rect(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let left = a[0].max(b[0]);
    let top = a[1].max(b[1]);
    let right = (a[0] + a[2]).min(b[0] + b[2]);
    let bottom = (a[1] + a[3]).min(b[1] + b[3]);
    let w = right - left;
    let h = bottom - top;
    (w >= 0.0 && h >= 0.0).then_some([left, top, w, h])
}

/// Look up an authored element by its `data-acacia-id`.
pub fn find_element<'a>(elements: &'a [DesignerElement], id: &str) -> Option<&'a DesignerElement> {
    if id.is_empty() {
        return None;
    }
    elements.iter().find(|element| element.id == id)
}

/// Returns whether `candidate_id` equals or descends from `ancestor_id`.
pub fn is_descendant_of(elements: &[DesignerElement], candidate_id: &str, ancestor_id: &str) -> bool {
    let mut current = Some(candidate_id);
    while let Some(id) = current {
        if id == ancestor_id {
            return true;
        }
        current = find_element(elements, id).and_then(|element| element.parent_id.as_deref());
    }
    false
}

/// Pick the topmost visible element carrying `data-acacia-id` at `canvas_point`.
pub fn hit_test_elements(elements: &[DesignerElement], canvas_point: [f32; 2]) -> Option<&DesignerElement> {
    elements
        .iter()
        .filter(|element| {
            if !element.visible {
                return false;
            }
            let effective = match element.clip_rect {
                Some(clip) => match intersect_rect(element.rect, clip) {
                    Some(clipped) => clipped,
                    None => return false,
                },
                None => element.rect,
            };
            rect_contains(effective, canvas_point)
        })
        .max_by_key(|element| (element.paint_order, element.depth))
}

/// Determine whether a tag can hold child elements inside a UI document.
pub fn tag_accepts_children(tag: &str) -> bool {
    matches!(
        tag.to_ascii_lowercase().as_str(),
        "panel"
            | "div"
            | "scroll-view"
            | "main"
            | "section"
            | "header"
            | "footer"
            | "nav"
            | "article"
            | "aside"
            | "ul"
            | "ol"
            | "li"
            | "form"
    )
}

/// Find a valid sibling reorder or container reparent drop target under
/// `canvas_point`, excluding `dragged_id` and its descendants.
pub fn find_reorder_target(
    elements: &[DesignerElement],
    dragged_id: &str,
    canvas_point: [f32; 2],
) -> Option<ReorderDropTarget> {
    let dragged = find_element(elements, dragged_id)?;
    let candidate = elements
        .iter()
        .filter(|element| {
            if !element.visible || element.id == dragged_id {
                return false;
            }
            if is_descendant_of(elements, &element.id, dragged_id) {
                return false;
            }
            if element.tag.eq_ignore_ascii_case("html") || element.tag.eq_ignore_ascii_case("body") {
                return false;
            }
            let effective = match element.clip_rect {
                Some(clip) => match intersect_rect(element.rect, clip) {
                    Some(clipped) => clipped,
                    None => return false,
                },
                None => element.rect,
            };
            rect_contains(effective, canvas_point)
        })
        .max_by_key(|element| (element.paint_order, element.depth))?;

    // Dropping over the dragged element's own current parent is only meaningful
    // when hovering a sibling; avoid spurious no-op "Into current parent" highlights
    // unless hovering an unrelated container.
    let same_parent_as_target = dragged.parent_id.as_deref() == Some(candidate.id.as_str());
    if same_parent_as_target {
        return None;
    }

    let candidate_parent_row = candidate
        .parent_id
        .as_deref()
        .and_then(|pid| find_element(elements, pid))
        .is_some_and(|parent| parent.flex_row);

    let [x, y, w, h] = candidate.rect;
    let bar_thickness: f32 = 3.0;
    let (fraction, axis_len) = if candidate_parent_row {
        ((canvas_point[0] - x) / w.max(1.0), w)
    } else {
        ((canvas_point[1] - y) / h.max(1.0), h)
    };
    let edge_ratio = if candidate.can_accept_children { 0.25 } else { 0.5 };
    let (position, indicator_rect) = if fraction < edge_ratio {
        let rect = if candidate_parent_row {
            [x, y, bar_thickness.min(axis_len), h]
        } else {
            [x, y, w, bar_thickness.min(axis_len)]
        };
        (DesignerDropPosition::Before, rect)
    } else if fraction > 1.0 - edge_ratio || !candidate.can_accept_children {
        let rect = if candidate_parent_row {
            [(x + w - bar_thickness).max(x), y, bar_thickness.min(axis_len), h]
        } else {
            [x, (y + h - bar_thickness).max(y), w, bar_thickness.min(axis_len)]
        };
        (DesignerDropPosition::After, rect)
    } else {
        (DesignerDropPosition::Into, candidate.rect)
    };

    Some(ReorderDropTarget {
        target_id: candidate.id.clone(),
        position,
        indicator_rect,
    })
}
