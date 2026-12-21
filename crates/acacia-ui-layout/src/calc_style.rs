use acacia_ui_style::{CalcId, LengthPercentage, TrackBreadth, TrackComponent, TrackRepeat, TrackSize};
use std::ops::{Deref, DerefMut};

/// Resolved `taffy::Style` paired with optional deferred `calc()` expressions.
///
/// Taffy is compiled without its `calc` feature so `CompactLength` never stores
/// raw pointers and `LayoutTree` stays compiler-safe for `Send` + `Sync`. Mixed
/// length-percentage `calc()` expressions live here as `CalcId` handles and are
/// resolved into pixel lengths on the node style right before Taffy reads them.
#[derive(Clone, Debug, Default)]
pub struct LayoutStyle {
    pub style: taffy::Style,
    pub(crate) calc: Option<Box<CalcOverrides>>,
}

impl PartialEq for LayoutStyle {
    fn eq(&self, other: &Self) -> bool {
        self.style == other.style
            && self.calc.as_ref().map(|entry| &entry.node) == other.calc.as_ref().map(|entry| &entry.node)
    }
}

impl Deref for LayoutStyle {
    type Target = taffy::Style;

    fn deref(&self) -> &Self::Target {
        &self.style
    }
}

impl DerefMut for LayoutStyle {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.style
    }
}

impl From<taffy::Style> for LayoutStyle {
    fn from(style: taffy::Style) -> Self {
        Self { style, calc: None }
    }
}

impl From<LayoutStyle> for taffy::Style {
    fn from(layout: LayoutStyle) -> Self {
        layout.style
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CalcOverrides {
    pub(crate) node: NodeCalc,
    pub(crate) expected: taffy::Style,
}

/// A deferred `min-*` or `max-*` limit that `taffy::LengthPercentageAuto`
/// cannot encode directly: a mixed `calc()` expression, an intrinsic sizing
/// keyword (`min-content`, `max-content`, `fit-content`), or `stretch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeferredLimit {
    Calc(CalcId),
    MinContent,
    MaxContent,
    FitContent,
    Stretch,
}

impl DeferredLimit {
    pub(crate) fn is_intrinsic(self) -> bool {
        matches!(self, Self::MinContent | Self::MaxContent | Self::FitContent)
    }
}

/// Measured `anchor-size()` values for an out-of-flow box's sizing and margin
/// properties.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnchoredSizes {
    pub width: Option<taffy::Dimension>,
    pub height: Option<taffy::Dimension>,
    pub min_width: Option<taffy::LengthPercentageAuto>,
    pub min_height: Option<taffy::LengthPercentageAuto>,
    pub max_width: Option<taffy::LengthPercentageAuto>,
    pub max_height: Option<taffy::LengthPercentageAuto>,
    pub margin: taffy::Rect<Option<taffy::LengthPercentageAuto>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NodeCalc {
    pub(crate) width: Option<CalcId>,
    pub(crate) height: Option<CalcId>,
    pub(crate) flex_basis: Option<CalcId>,
    pub(crate) min_width: Option<DeferredLimit>,
    pub(crate) min_height: Option<DeferredLimit>,
    pub(crate) max_width: Option<DeferredLimit>,
    pub(crate) max_height: Option<DeferredLimit>,
    pub(crate) margin: taffy::Rect<Option<CalcId>>,
    pub(crate) padding: taffy::Rect<Option<(CalcId, f32)>>,
    pub(crate) border: taffy::Rect<Option<CalcId>>,
    pub(crate) inset: taffy::Rect<Option<CalcId>>,
    /// What the caller last measured each deferred inset that reads an
    /// `anchor()` to (`LayoutTree::set_anchored_insets`), kept for the side's
    /// `CalcId` and read while the box is out of flow.
    pub(crate) anchored: taffy::Rect<Option<taffy::LengthPercentageAuto>>,
    /// What the caller last measured each deferred sizing or margin slot that
    /// reads an `anchor-size()` to (`LayoutTree::set_anchored_sizes`).
    pub(crate) anchored_sizes: AnchoredSizes,
    pub(crate) column_gap: Option<CalcId>,
    pub(crate) row_gap: Option<CalcId>,
    pub(crate) grid_template_columns: Option<Vec<TrackComponent>>,
    pub(crate) grid_template_rows: Option<Vec<TrackComponent>>,
    pub(crate) grid_auto_columns: Option<Vec<TrackSize>>,
    pub(crate) grid_auto_rows: Option<Vec<TrackSize>>,
}

impl NodeCalc {
    pub(crate) fn is_empty(&self) -> bool {
        self.width.is_none()
            && self.height.is_none()
            && self.flex_basis.is_none()
            && self.min_width.is_none()
            && self.min_height.is_none()
            && self.max_width.is_none()
            && self.max_height.is_none()
            && rect_is_empty(&self.margin)
            && rect_is_empty(&self.padding)
            && rect_is_empty(&self.border)
            && rect_is_empty(&self.inset)
            && self.column_gap.is_none()
            && self.row_gap.is_none()
            && self.grid_template_columns.is_none()
            && self.grid_template_rows.is_none()
            && self.grid_auto_columns.is_none()
            && self.grid_auto_rows.is_none()
    }

    pub(crate) fn has_intrinsic_limits(&self) -> bool {
        self.min_width.is_some_and(DeferredLimit::is_intrinsic)
            || self.min_height.is_some_and(DeferredLimit::is_intrinsic)
            || self.max_width.is_some_and(DeferredLimit::is_intrinsic)
            || self.max_height.is_some_and(DeferredLimit::is_intrinsic)
    }

    /// Resolve node box properties against the containing block's percentage basis.
    pub(crate) fn resolve_box(
        &self,
        style: &mut taffy::Style,
        parent_size: taffy::Size<Option<f32>>,
        flex_basis_parent: Option<f32>,
    ) {
        let anchored = if style.position.is_out_of_flow() {
            self.anchored
        } else {
            taffy::Rect::default()
        };
        let anchored_sizes = if style.position.is_out_of_flow() {
            self.anchored_sizes
        } else {
            AnchoredSizes::default()
        };
        resolve_anchored_margin(
            self.margin.left,
            anchored_sizes.margin.left,
            parent_size.width,
            &mut style.margin.left,
        );
        resolve_anchored_margin(
            self.margin.right,
            anchored_sizes.margin.right,
            parent_size.width,
            &mut style.margin.right,
        );
        resolve_anchored_margin(
            self.margin.top,
            anchored_sizes.margin.top,
            parent_size.width,
            &mut style.margin.top,
        );
        resolve_anchored_margin(
            self.margin.bottom,
            anchored_sizes.margin.bottom,
            parent_size.width,
            &mut style.margin.bottom,
        );

        resolve_pad_side(self.padding.left, parent_size.width, &mut style.padding.left);
        resolve_pad_side(self.padding.right, parent_size.width, &mut style.padding.right);
        resolve_pad_side(self.padding.top, parent_size.width, &mut style.padding.top);
        resolve_pad_side(self.padding.bottom, parent_size.width, &mut style.padding.bottom);

        resolve_lp_zero(self.border.left, parent_size.width, &mut style.border.left);
        resolve_lp_zero(self.border.right, parent_size.width, &mut style.border.right);
        resolve_lp_zero(self.border.top, parent_size.width, &mut style.border.top);
        resolve_lp_zero(self.border.bottom, parent_size.width, &mut style.border.bottom);

        use taffy::ResolveOrZero;
        let resolved_margin = style.margin.resolve_or_zero(parent_size.width, |_, _| 0.0);
        let box_adj = if style.box_sizing == taffy::BoxSizing::ContentBox {
            let pad = style.padding.resolve_or_zero(parent_size.width, |_, _| 0.0);
            let bdr = style.border.resolve_or_zero(parent_size.width, |_, _| 0.0);
            taffy::Size {
                width: pad.left + pad.right + bdr.left + bdr.right,
                height: pad.top + pad.bottom + bdr.top + bdr.bottom,
            }
        } else {
            taffy::Size::ZERO
        };

        resolve_anchored_dim(
            self.width,
            anchored_sizes.width,
            parent_size.width,
            &mut style.size.width,
        );
        resolve_anchored_dim(
            self.height,
            anchored_sizes.height,
            parent_size.height,
            &mut style.size.height,
        );
        resolve_dim(self.flex_basis, flex_basis_parent, &mut style.flex_basis);
        resolve_limit(
            self.min_width,
            anchored_sizes.min_width,
            parent_size.width,
            resolved_margin.left + resolved_margin.right,
            box_adj.width,
            true,
            &mut style.min_size.width,
        );
        resolve_limit(
            self.min_height,
            anchored_sizes.min_height,
            parent_size.height,
            resolved_margin.top + resolved_margin.bottom,
            box_adj.height,
            true,
            &mut style.min_size.height,
        );
        resolve_limit(
            self.max_width,
            anchored_sizes.max_width,
            parent_size.width,
            resolved_margin.left + resolved_margin.right,
            box_adj.width,
            false,
            &mut style.max_size.width,
        );
        resolve_limit(
            self.max_height,
            anchored_sizes.max_height,
            parent_size.height,
            resolved_margin.top + resolved_margin.bottom,
            box_adj.height,
            false,
            &mut style.max_size.height,
        );

        resolve_inset(self.inset.left, anchored.left, parent_size.width, &mut style.inset.left);
        resolve_inset(
            self.inset.right,
            anchored.right,
            parent_size.width,
            &mut style.inset.right,
        );
        resolve_inset(self.inset.top, anchored.top, parent_size.height, &mut style.inset.top);
        resolve_inset(
            self.inset.bottom,
            anchored.bottom,
            parent_size.height,
            &mut style.inset.bottom,
        );
    }

    /// Keep what `previous` measured for each inset side whose deferred
    /// `CalcId` is unchanged: a restyle that leaves an `anchor()` as it was
    /// leaves its anchor where layout last found it.
    pub(crate) fn keep_anchored(&mut self, previous: &Self) {
        let keep = |side: Option<CalcId>, before: Option<CalcId>, measured: Option<taffy::LengthPercentageAuto>| {
            if side.is_some() && side == before {
                measured
            } else {
                None
            }
        };
        self.anchored = taffy::Rect {
            left: keep(self.inset.left, previous.inset.left, previous.anchored.left),
            right: keep(self.inset.right, previous.inset.right, previous.anchored.right),
            top: keep(self.inset.top, previous.inset.top, previous.anchored.top),
            bottom: keep(self.inset.bottom, previous.inset.bottom, previous.anchored.bottom),
        };
        let keep_limit = |now: Option<DeferredLimit>,
                          before: Option<DeferredLimit>,
                          measured: Option<taffy::LengthPercentageAuto>| {
            if matches!(now, Some(DeferredLimit::Calc(_))) && now == before {
                measured
            } else {
                None
            }
        };
        let keep_dim = |now: Option<CalcId>, before: Option<CalcId>, measured: Option<taffy::Dimension>| {
            if now.is_some() && now == before { measured } else { None }
        };
        self.anchored_sizes = AnchoredSizes {
            width: keep_dim(self.width, previous.width, previous.anchored_sizes.width),
            height: keep_dim(self.height, previous.height, previous.anchored_sizes.height),
            min_width: keep_limit(self.min_width, previous.min_width, previous.anchored_sizes.min_width),
            min_height: keep_limit(self.min_height, previous.min_height, previous.anchored_sizes.min_height),
            max_width: keep_limit(self.max_width, previous.max_width, previous.anchored_sizes.max_width),
            max_height: keep_limit(self.max_height, previous.max_height, previous.anchored_sizes.max_height),
            margin: taffy::Rect {
                left: keep(
                    self.margin.left,
                    previous.margin.left,
                    previous.anchored_sizes.margin.left,
                ),
                right: keep(
                    self.margin.right,
                    previous.margin.right,
                    previous.anchored_sizes.margin.right,
                ),
                top: keep(self.margin.top, previous.margin.top, previous.anchored_sizes.margin.top),
                bottom: keep(
                    self.margin.bottom,
                    previous.margin.bottom,
                    previous.anchored_sizes.margin.bottom,
                ),
            },
        };
    }

    /// Take `measured` for each deferred sizing or margin slot and report
    /// whether any changed.
    pub(crate) fn set_anchored_sizes(&mut self, measured: AnchoredSizes) -> bool {
        let is_calc = |limit: Option<DeferredLimit>| matches!(limit, Some(DeferredLimit::Calc(_)));
        let anchored_sizes = AnchoredSizes {
            width: self.width.and(measured.width),
            height: self.height.and(measured.height),
            min_width: is_calc(self.min_width).then_some(measured.min_width).flatten(),
            min_height: is_calc(self.min_height).then_some(measured.min_height).flatten(),
            max_width: is_calc(self.max_width).then_some(measured.max_width).flatten(),
            max_height: is_calc(self.max_height).then_some(measured.max_height).flatten(),
            margin: taffy::Rect {
                left: self.margin.left.and(measured.margin.left),
                right: self.margin.right.and(measured.margin.right),
                top: self.margin.top.and(measured.margin.top),
                bottom: self.margin.bottom.and(measured.margin.bottom),
            },
        };
        let changed = anchored_sizes != self.anchored_sizes;
        self.anchored_sizes = anchored_sizes;
        changed
    }

    /// Take `measured` for each side whose inset is deferred, and report
    /// whether any side changed.
    pub(crate) fn set_anchored(&mut self, measured: taffy::Rect<Option<taffy::LengthPercentageAuto>>) -> bool {
        let anchored = taffy::Rect {
            left: self.inset.left.and(measured.left),
            right: self.inset.right.and(measured.right),
            top: self.inset.top.and(measured.top),
            bottom: self.inset.bottom.and(measured.bottom),
        };
        let changed = anchored != self.anchored;
        self.anchored = anchored;
        changed
    }

    /// Resolve container-inner-size properties (`gap` and grid track `fit-content()`).
    pub(crate) fn resolve_container(&self, style: &mut taffy::Style, inner_size: taffy::Size<Option<f32>>) {
        resolve_lp_zero(self.column_gap, inner_size.width, &mut style.gap.width);
        resolve_lp_zero(self.row_gap, inner_size.height, &mut style.gap.height);

        if let Some(components) = &self.grid_template_columns {
            let (tracks, _) = convert_track_list_with(components, |id| resolve_fit_content(id, inner_size.width));
            style.grid_template_columns = tracks;
        }
        if let Some(components) = &self.grid_template_rows {
            let (tracks, _) = convert_track_list_with(components, |id| resolve_fit_content(id, inner_size.height));
            style.grid_template_rows = tracks;
        }
        if let Some(tracks) = &self.grid_auto_columns {
            style.grid_auto_columns = tracks
                .iter()
                .map(|track| convert_track_sizing_with(track, &|id| resolve_fit_content(id, inner_size.width)))
                .collect();
        }
        if let Some(tracks) = &self.grid_auto_rows {
            style.grid_auto_rows = tracks
                .iter()
                .map(|track| convert_track_sizing_with(track, &|id| resolve_fit_content(id, inner_size.height)))
                .collect();
        }
    }
}

impl LayoutStyle {
    pub(crate) fn with_calc(style: taffy::Style, node: NodeCalc) -> Self {
        if node.is_empty() {
            Self { style, calc: None }
        } else {
            let expected = style.clone();
            Self {
                style,
                calc: Some(Box::new(CalcOverrides { node, expected })),
            }
        }
    }

    pub(crate) fn into_parts(self) -> (taffy::Style, Option<Box<NodeCalc>>) {
        let Self { style, calc } = self;
        let Some(overrides) = calc else {
            return (style, None);
        };
        let CalcOverrides { mut node, expected } = *overrides;
        macro_rules! drop_if_edited {
            ($slot:expr, $cur:expr, $exp:expr) => {
                if $cur != $exp {
                    $slot = None;
                }
            };
        }
        drop_if_edited!(node.width, style.size.width, expected.size.width);
        drop_if_edited!(node.height, style.size.height, expected.size.height);
        drop_if_edited!(node.flex_basis, style.flex_basis, expected.flex_basis);
        drop_if_edited!(node.min_width, style.min_size.width, expected.min_size.width);
        drop_if_edited!(node.min_height, style.min_size.height, expected.min_size.height);
        drop_if_edited!(node.max_width, style.max_size.width, expected.max_size.width);
        drop_if_edited!(node.max_height, style.max_size.height, expected.max_size.height);

        drop_if_edited!(node.margin.left, style.margin.left, expected.margin.left);
        drop_if_edited!(node.margin.right, style.margin.right, expected.margin.right);
        drop_if_edited!(node.margin.top, style.margin.top, expected.margin.top);
        drop_if_edited!(node.margin.bottom, style.margin.bottom, expected.margin.bottom);

        drop_if_edited!(node.padding.left, style.padding.left, expected.padding.left);
        drop_if_edited!(node.padding.right, style.padding.right, expected.padding.right);
        drop_if_edited!(node.padding.top, style.padding.top, expected.padding.top);
        drop_if_edited!(node.padding.bottom, style.padding.bottom, expected.padding.bottom);

        drop_if_edited!(node.border.left, style.border.left, expected.border.left);
        drop_if_edited!(node.border.right, style.border.right, expected.border.right);
        drop_if_edited!(node.border.top, style.border.top, expected.border.top);
        drop_if_edited!(node.border.bottom, style.border.bottom, expected.border.bottom);

        drop_if_edited!(node.inset.left, style.inset.left, expected.inset.left);
        drop_if_edited!(node.inset.right, style.inset.right, expected.inset.right);
        drop_if_edited!(node.inset.top, style.inset.top, expected.inset.top);
        drop_if_edited!(node.inset.bottom, style.inset.bottom, expected.inset.bottom);

        drop_if_edited!(node.column_gap, style.gap.width, expected.gap.width);
        drop_if_edited!(node.row_gap, style.gap.height, expected.gap.height);

        drop_if_edited!(
            node.grid_template_columns,
            style.grid_template_columns,
            expected.grid_template_columns
        );
        drop_if_edited!(
            node.grid_template_rows,
            style.grid_template_rows,
            expected.grid_template_rows
        );
        drop_if_edited!(
            node.grid_auto_columns,
            style.grid_auto_columns,
            expected.grid_auto_columns
        );
        drop_if_edited!(node.grid_auto_rows, style.grid_auto_rows, expected.grid_auto_rows);

        let calc = (!node.is_empty()).then(|| Box::new(node));
        (style, calc)
    }
}

fn rect_is_empty<T>(rect: &taffy::Rect<Option<T>>) -> bool {
    rect.left.is_none() && rect.right.is_none() && rect.top.is_none() && rect.bottom.is_none()
}

fn resolve_dim(calc: Option<CalcId>, basis: Option<f32>, dst: &mut taffy::Dimension) {
    if let Some(id) = calc {
        *dst = basis.map_or_else(taffy::Dimension::auto, |b| taffy::Dimension::length(id.evaluate(b)));
    }
}

fn resolve_anchored_dim(
    calc: Option<CalcId>,
    anchored: Option<taffy::Dimension>,
    basis: Option<f32>,
    dst: &mut taffy::Dimension,
) {
    let Some(id) = calc else {
        return;
    };
    *dst = match (anchored, basis) {
        (Some(measured), _) => measured,
        (None, Some(b)) => id
            .evaluate_anchored_with(b, &mut |_, _| None, &mut |_, _| None)
            .map_or_else(taffy::Dimension::auto, taffy::Dimension::length),
        (None, None) => taffy::Dimension::auto(),
    };
}

/// A deferred inset: what the caller measured its `anchor()` to, or else the
/// expression against `basis` with no anchor to measure, where an `anchor()`
/// is its fallback and one without a fallback leaves the inset `auto`, as a
/// declaration invalid at computed-value time does (CSS Anchor Positioning 1
/// § 3.2.1).
fn resolve_inset(
    calc: Option<CalcId>,
    anchored: Option<taffy::LengthPercentageAuto>,
    basis: Option<f32>,
    dst: &mut taffy::LengthPercentageAuto,
) {
    let Some(id) = calc else {
        return;
    };
    *dst = match (anchored, basis) {
        (Some(measured), _) => measured,
        (None, Some(b)) => id
            .evaluate_anchored_with(b, &mut |_, _| None, &mut |_, _| None)
            .map_or_else(taffy::LengthPercentageAuto::auto, taffy::LengthPercentageAuto::length),
        (None, None) => taffy::LengthPercentageAuto::auto(),
    };
}

fn resolve_limit(
    limit: Option<DeferredLimit>,
    anchored: Option<taffy::LengthPercentageAuto>,
    basis: Option<f32>,
    margin_sum: f32,
    box_adj: f32,
    is_min: bool,
    dst: &mut taffy::LengthPercentageAuto,
) {
    match limit {
        Some(DeferredLimit::Calc(id)) => {
            *dst = match (anchored, basis) {
                (Some(measured), _) => measured,
                (None, Some(b)) => id
                    .evaluate_anchored_with(b, &mut |_, _| None, &mut |_, _| None)
                    .map_or_else(taffy::LengthPercentageAuto::auto, taffy::LengthPercentageAuto::length),
                (None, None) => taffy::LengthPercentageAuto::auto(),
            };
        }
        Some(DeferredLimit::Stretch) => {
            *dst = match basis {
                Some(b) => {
                    let outer = (b - margin_sum).max(0.0);
                    taffy::LengthPercentageAuto::length((outer - box_adj).max(0.0))
                }
                None if is_min => taffy::LengthPercentageAuto::length(0.0),
                None => taffy::LengthPercentageAuto::auto(),
            };
        }
        _ => {}
    }
}

fn resolve_anchored_margin(
    calc: Option<CalcId>,
    anchored: Option<taffy::LengthPercentageAuto>,
    basis: Option<f32>,
    dst: &mut taffy::LengthPercentageAuto,
) {
    let Some(id) = calc else {
        return;
    };
    *dst = match (anchored, basis) {
        (Some(measured), _) => measured,
        (None, Some(b)) => id
            .evaluate_anchored_with(b, &mut |_, _| None, &mut |_, _| None)
            .map_or_else(
                || taffy::LengthPercentageAuto::length(0.0),
                taffy::LengthPercentageAuto::length,
            ),
        (None, None) => taffy::LengthPercentageAuto::length(0.0),
    };
}

fn resolve_lp_zero(calc: Option<CalcId>, basis: Option<f32>, dst: &mut taffy::LengthPercentage) {
    if let Some(id) = calc {
        *dst = taffy::LengthPercentage::length(basis.map_or(0.0, |b| id.evaluate(b)));
    }
}

fn resolve_pad_side(calc: Option<(CalcId, f32)>, basis: Option<f32>, dst: &mut taffy::LengthPercentage) {
    if let Some((id, extra)) = calc {
        *dst = taffy::LengthPercentage::length(basis.map_or(0.0, |b| id.evaluate(b)) + extra);
    }
}

fn resolve_fit_content(id: CalcId, basis: Option<f32>) -> taffy::MaxTrackSizingFunction {
    match basis {
        Some(b) => taffy::MaxTrackSizingFunction::fit_content_px(id.evaluate(b)),
        // Match Taffy's indefinite fit-content(%) / calc() semantics: no outer limit.
        None => taffy::MaxTrackSizingFunction::fit_content_percent(1.0),
    }
}

pub(crate) fn tracks_have_calc(tracks: &[TrackSize]) -> bool {
    tracks
        .iter()
        .any(|track| matches!(track.max, TrackBreadth::FitContent(LengthPercentage::Calc(_))))
}

pub(crate) fn components_have_calc(components: &[TrackComponent]) -> bool {
    components.iter().any(|component| match component {
        TrackComponent::Single(track) => matches!(track.max, TrackBreadth::FitContent(LengthPercentage::Calc(_))),
        TrackComponent::Repeat { tracks, .. } => tracks_have_calc(tracks),
        TrackComponent::LineNames(_) => false,
    })
}

pub(crate) fn convert_track_sizing_with(
    track: &TrackSize,
    calc_fit_content: &impl Fn(CalcId) -> taffy::MaxTrackSizingFunction,
) -> taffy::TrackSizingFunction {
    let min = match track.min {
        TrackBreadth::Px(value) => taffy::MinTrackSizingFunction::length(value),
        TrackBreadth::Percent(value) => taffy::MinTrackSizingFunction::percent(value / 100.0),
        TrackBreadth::MinContent => taffy::MinTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => taffy::MinTrackSizingFunction::max_content(),
        TrackBreadth::Auto | TrackBreadth::Fr(_) | TrackBreadth::FitContent(_) => taffy::MinTrackSizingFunction::auto(),
    };
    let max = match track.max {
        TrackBreadth::Px(value) => taffy::MaxTrackSizingFunction::length(value),
        TrackBreadth::Percent(value) => taffy::MaxTrackSizingFunction::percent(value / 100.0),
        TrackBreadth::Fr(value) => taffy::MaxTrackSizingFunction::fr(value),
        TrackBreadth::MinContent => taffy::MaxTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => taffy::MaxTrackSizingFunction::max_content(),
        TrackBreadth::Auto => taffy::MaxTrackSizingFunction::auto(),
        TrackBreadth::FitContent(LengthPercentage::Px(value)) => taffy::MaxTrackSizingFunction::fit_content_px(value),
        TrackBreadth::FitContent(LengthPercentage::Percent(value)) => {
            taffy::MaxTrackSizingFunction::fit_content_percent(value / 100.0)
        }
        TrackBreadth::FitContent(LengthPercentage::Calc(id)) => calc_fit_content(id),
    };
    taffy::TrackSizingFunction { min, max }
}

pub(crate) fn convert_track_list_with<S: taffy::CheapCloneStr>(
    components: &[TrackComponent],
    calc_fit_content: impl Fn(CalcId) -> taffy::MaxTrackSizingFunction,
) -> (Vec<taffy::GridTemplateComponent<S>>, Vec<Vec<S>>) {
    let mut tracks = Vec::new();
    let mut names = vec![Vec::new()];
    for component in components {
        match component {
            TrackComponent::LineNames(list) => {
                names
                    .last_mut()
                    .unwrap()
                    .extend(list.iter().map(|name| S::from(name.as_str())));
            }
            TrackComponent::Single(track) => {
                tracks.push(taffy::GridTemplateComponent::Single(convert_track_sizing_with(
                    track,
                    &calc_fit_content,
                )));
                names.push(Vec::new());
            }
            TrackComponent::Repeat { count, tracks: rep } => {
                tracks.push(taffy::GridTemplateComponent::Repeat(taffy::GridTemplateRepetition {
                    count: match count {
                        TrackRepeat::Count(count) => taffy::RepetitionCount::Count(*count),
                        TrackRepeat::AutoFill => taffy::RepetitionCount::AutoFill,
                        TrackRepeat::AutoFit => taffy::RepetitionCount::AutoFit,
                    },
                    tracks: rep
                        .iter()
                        .map(|track| convert_track_sizing_with(track, &calc_fit_content))
                        .collect(),
                    line_names: Vec::new(),
                }));
                names.push(Vec::new());
            }
        }
    }
    if names.iter().all(Vec::is_empty) {
        names.clear();
    }
    (tracks, names)
}
