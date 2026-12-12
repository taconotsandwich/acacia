//! Column widths: what each cell asks of its columns, the automatic
//! layout's distribution (CSS 2.1 §17.5.2.2) and the fixed layout's
//! first-row widths (CSS 2.1 §17.5.2.1).

use super::grid::Grid;
use super::{LayoutTree, LayoutTreeView, UiNodeData, input, length, no_calc, percent};
use taffy::{
    AvailableSpace, BoxSizing, LayoutInput, LayoutOutput, LayoutPartialTree, NodeId, RequestedAxis, ResolveOrZero,
    RunMode, SizingMode,
};

/// A column's (or row's) size bounds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Metric {
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) percent: Option<f32>,
    /// A length width fixes the column's maximum.
    pub(super) fixed: bool,
}

/// Grows the `field` of `tracks` until they sum to `need`, in proportion
/// to their maximums, or evenly when every maximum is 0.
pub(super) fn grow(tracks: &mut [Metric], need: f32, field: impl Fn(&mut Metric) -> &mut f32) {
    let have: f32 = tracks.iter_mut().map(|track| *field(track)).sum();
    if need <= have || tracks.is_empty() {
        return;
    }
    let deficit = need - have;
    let total: f32 = tracks.iter().map(|track| track.max).sum();
    let count = tracks.len() as f32;
    for track in tracks.iter_mut() {
        let share = if total > 0.0 { track.max / total } else { 1.0 / count };
        *field(track) += deficit * share;
    }
}

/// The border-box widths a cell asks of the columns it spans: its
/// min-content width at least its `min-width`, and its max-content width
/// or the length its `width` names.
pub(super) fn cell_widths<M>(view: &mut LayoutTreeView<'_, M>, cell: NodeId, anonymous: bool) -> Metric
where
    M: FnMut(LayoutInput, NodeId, Option<&mut UiNodeData>, &taffy::Style) -> LayoutOutput,
{
    let sizing = if anonymous {
        SizingMode::InherentSize
    } else {
        SizingMode::ContentSize
    };
    let mut probe = |space| {
        let mut request = input(RunMode::ComputeSize, sizing, RequestedAxis::Horizontal);
        request.available_space.width = space;
        view.compute_child_layout(cell, request).size.width
    };
    let min_content = probe(AvailableSpace::MinContent);
    let max_content = probe(AvailableSpace::MaxContent);
    if anonymous {
        return Metric {
            min: min_content,
            max: max_content.max(min_content),
            percent: None,
            fixed: false,
        };
    }
    let style = &view.tree.node(cell).style;
    let edges = style.padding.resolve_or_zero(None, no_calc);
    let border = style.border.resolve_or_zero(None, no_calc);
    let adjust = if style.box_sizing == BoxSizing::ContentBox {
        edges.left + edges.right + border.left + border.right
    } else {
        0.0
    };
    let width = percent(style.size.width.into_raw())
        .is_none()
        .then(|| length(style.size.width.into_raw(), None))
        .flatten()
        .map(|width| width + adjust);
    let min_width = length(style.min_size.width.into_raw(), None).map_or(0.0, |width| width + adjust);
    let min = min_content.max(min_width);
    Metric {
        min,
        max: width.unwrap_or(max_content).max(min),
        percent: percent(style.size.width.into_raw()),
        fixed: width.is_some(),
    }
}

/// Column widths summing to `target` from the columns' bounds: the
/// narrowest of the guesses at minimum, percentage, fixed and maximum
/// widths whose sum reaches `target`, interpolated from the one before,
/// with any width past every maximum going to the automatic columns.
pub(super) fn distribute(metrics: &[Metric], target: f32) -> Vec<f32> {
    let percent_guess = |metric: &Metric| metric.percent.map_or(metric.min, |p| metric.min.max(p * target));
    let guesses: [Vec<f32>; 4] = [
        metrics.iter().map(|metric| metric.min).collect(),
        metrics.iter().map(percent_guess).collect(),
        metrics
            .iter()
            .map(|metric| match (metric.percent, metric.fixed) {
                (Some(_), _) => percent_guess(metric),
                (None, true) => metric.max,
                (None, false) => metric.min,
            })
            .collect(),
        metrics
            .iter()
            .map(|metric| {
                if metric.percent.is_some() {
                    percent_guess(metric)
                } else {
                    metric.max
                }
            })
            .collect(),
    ];
    let sums: Vec<f32> = guesses.iter().map(|guess| guess.iter().sum()).collect();
    if target <= sums[0] {
        return guesses[0].clone();
    }
    for step in 0..3 {
        if target <= sums[step + 1] {
            let range = sums[step + 1] - sums[step];
            let t = if range > 0.0 {
                (target - sums[step]) / range
            } else {
                1.0
            };
            return guesses[step]
                .iter()
                .zip(&guesses[step + 1])
                .map(|(from, to)| from + (to - from) * t)
                .collect();
        }
    }
    let mut widths = guesses[3].clone();
    let extra = target - sums[3];
    let pick = |wanted: &dyn Fn(&Metric) -> bool| -> Vec<usize> {
        (0..metrics.len()).filter(|&index| wanted(&metrics[index])).collect()
    };
    let recipients = [
        pick(&|metric| metric.percent.is_none() && !metric.fixed),
        pick(&|metric| metric.percent.is_none()),
        pick(&|_| true),
    ]
    .into_iter()
    .find(|indices| !indices.is_empty())
    .unwrap_or_default();
    let total: f32 = recipients.iter().map(|&index| widths[index]).sum();
    let count = recipients.len() as f32;
    for &index in &recipients {
        let share = if total > 0.0 {
            widths[index] / total
        } else {
            1.0 / count
        };
        widths[index] += extra * share;
    }
    widths
}

/// Column widths of the fixed table layout: the columns' own widths, then
/// the widths of the cells in the first row, with what `inner` has left
/// shared by the columns neither sets.
pub(super) fn fixed_widths(tree: &LayoutTree, grid: &Grid, inner: f32, spacing: f32) -> Vec<f32> {
    let mut widths: Vec<Option<f32>> = grid
        .columns
        .iter()
        .map(|column| length(column.width.into_raw(), Some(inner)))
        .collect();
    for cell in grid.cells.iter().filter(|cell| cell.row == 0 && !cell.anonymous) {
        let style = &tree.node(cell.node).style;
        let Some(width) = length(style.size.width.into_raw(), Some(inner)) else {
            continue;
        };
        let adjust = if style.box_sizing == BoxSizing::ContentBox {
            let padding = style.padding.resolve_or_zero(Some(inner), no_calc);
            let border = style.border.resolve_or_zero(Some(inner), no_calc);
            padding.left + padding.right + border.left + border.right
        } else {
            0.0
        };
        let each = ((width + adjust - spacing * (cell.columns - 1) as f32) / cell.columns as f32).max(0.0);
        for slot in &mut widths[cell.column..cell.column + cell.columns] {
            slot.get_or_insert(each);
        }
    }
    let assigned: f32 = widths.iter().flatten().sum();
    let open = widths.iter().filter(|width| width.is_none()).count();
    let rest = (inner - assigned).max(0.0);
    if open > 0 {
        return widths
            .into_iter()
            .map(|width| width.unwrap_or(rest / open as f32))
            .collect();
    }
    let count = widths.len() as f32;
    widths
        .into_iter()
        .flatten()
        .map(|width| {
            let share = if assigned > 0.0 { width / assigned } else { 1.0 / count };
            width + rest * share
        })
        .collect()
}
