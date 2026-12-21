use taffy::prelude::TaffyMaxContent;
use taffy::{
    AvailableSpace, BoxSizing, CompactLength, LayoutInput, LayoutOutput, MaybeResolve, ResolveOrZero, RunMode, Size,
};

use super::UINodeData;
use super::inline::InlineLayoutDelegate;

/// Measure a leaf node, handling intrinsic sizing keywords (`min-content`,
/// `max-content`, `fit-content`) left unresolved by callers and CSS 2.1 §10.4
/// / CSS Sizing 4 replaced-element min/max aspect-ratio constraint resolution.
pub(super) fn measure_leaf<D: InlineLayoutDelegate + ?Sized>(
    node_id: taffy::NodeId,
    mut inputs: LayoutInput,
    style: &taffy::Style,
    data: &mut UINodeData,
    delegate: &mut D,
) -> LayoutOutput {
    if inputs.sizing_mode == taffy::SizingMode::InherentSize {
        resolve_keyword_axis(node_id, &mut inputs, style, data, delegate, true);
        resolve_keyword_axis(node_id, &mut inputs, style, data, delegate, false);
    }

    if let Some(output) = measure_replaced_constrained(node_id, inputs, style, data, delegate) {
        return output;
    }

    let mut output = taffy::compute_leaf_layout(
        inputs,
        style,
        |_, _| 0.0,
        |known, available| delegate.measure(known, available, node_id, Some(&mut *data), style),
    );
    if output.baselines.first.is_none() {
        if let Some(baseline) = data.explicit_baseline {
            output.baselines = taffy::Baselines::from_first(Some(baseline));
        } else if let Some(content_baseline) = data.measured_baseline {
            let padding_top = style.padding.top.resolve_or_zero(inputs.parent_size.width, |_, _| 0.0);
            let border_top = style.border.top.resolve_or_zero(inputs.parent_size.width, |_, _| 0.0);
            output.baselines = taffy::Baselines::from_first(Some(padding_top + border_top + content_baseline));
        }
    }
    output
}

fn resolve_keyword_axis<D: InlineLayoutDelegate + ?Sized>(
    node_id: taffy::NodeId,
    inputs: &mut LayoutInput,
    style: &taffy::Style,
    data: &mut UINodeData,
    delegate: &mut D,
    horizontal: bool,
) {
    let known = if horizontal {
        inputs.known_dimensions.width
    } else {
        inputs.known_dimensions.height
    };
    if known.is_some() {
        return;
    }
    let tag = if horizontal {
        style.size.width.into_raw().tag()
    } else {
        style.size.height.into_raw().tag()
    };
    let set_space = |inp: &mut LayoutInput, space: AvailableSpace| {
        if horizontal {
            inp.available_space.width = space;
        } else {
            inp.available_space.height = space;
        }
    };
    let get_space = |inp: &LayoutInput| {
        if horizontal {
            inp.available_space.width
        } else {
            inp.available_space.height
        }
    };
    let pick_axis = |size: Size<f32>| if horizontal { size.width } else { size.height };
    match tag {
        CompactLength::MIN_CONTENT_TAG => set_space(inputs, AvailableSpace::MinContent),
        CompactLength::MAX_CONTENT_TAG => set_space(inputs, AvailableSpace::MaxContent),
        CompactLength::FIT_CONTENT_KEYWORD_TAG => {
            if let AvailableSpace::Definite(avail) = get_space(inputs) {
                let mut probe = *inputs;
                probe.run_mode = RunMode::ComputeSize;
                set_space(&mut probe, AvailableSpace::MaxContent);
                let max_v = pick_axis(
                    taffy::compute_leaf_layout(
                        probe,
                        style,
                        |_, _| 0.0,
                        |k, a| delegate.measure(k, a, node_id, Some(&mut *data), style),
                    )
                    .size,
                );
                if max_v <= avail {
                    set_space(inputs, AvailableSpace::MaxContent);
                } else {
                    set_space(&mut probe, AvailableSpace::MinContent);
                    let min_v = pick_axis(
                        taffy::compute_leaf_layout(
                            probe,
                            style,
                            |_, _| 0.0,
                            |k, a| delegate.measure(k, a, node_id, Some(&mut *data), style),
                        )
                        .size,
                    );
                    if min_v >= avail {
                        set_space(inputs, AvailableSpace::MinContent);
                    }
                }
            }
        }
        _ => {}
    }
}

fn measure_replaced_constrained<D: InlineLayoutDelegate + ?Sized>(
    node_id: taffy::NodeId,
    inputs: LayoutInput,
    style: &taffy::Style,
    data: &mut UINodeData,
    delegate: &mut D,
) -> Option<LayoutOutput> {
    if !style.item_is_replaced
        || inputs.sizing_mode != taffy::SizingMode::InherentSize
        || !style.size.width.is_auto()
        || !style.size.height.is_auto()
        || (inputs.known_dimensions.width.is_some() && inputs.known_dimensions.height.is_some())
    {
        return None;
    }
    let min_raw = style.min_size.maybe_resolve(inputs.parent_size, |_, _| 0.0);
    let max_raw = style.max_size.maybe_resolve(inputs.parent_size, |_, _| 0.0);
    if min_raw.width.is_none() && max_raw.width.is_none() && min_raw.height.is_none() && max_raw.height.is_none() {
        return None;
    }
    let padding = style.padding.resolve_or_zero(inputs.parent_size.width, |_, _| 0.0);
    let border = style.border.resolve_or_zero(inputs.parent_size.width, |_, _| 0.0);
    let pb = Size {
        width: padding.left + padding.right + border.left + border.right,
        height: padding.top + padding.bottom + border.top + border.bottom,
    };
    let measured = delegate.measure(Size::NONE, Size::MAX_CONTENT, node_id, Some(&mut *data), style);
    let in_box = if style.box_sizing == BoxSizing::BorderBox {
        pb
    } else {
        Size::ZERO
    };
    let out_box = Size {
        width: pb.width - in_box.width,
        height: pb.height - in_box.height,
    };
    let w0 = measured.width + in_box.width;
    let h0 = measured.height + in_box.height;
    if w0 <= 0.0 || h0 <= 0.0 {
        return None;
    }
    let ratio = style
        .aspect_ratio
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or(w0 / h0);
    let (rw, rh) = resolve_replaced_constraints(w0, h0, ratio, min_raw, max_raw);
    let final_size = match (inputs.known_dimensions.width, inputs.known_dimensions.height) {
        (Some(kw), None) => {
            let kw_box = (kw - out_box.width).max(0.0);
            let kh_box = clamp_axis(kw_box / ratio, min_raw.height, max_raw.height);
            Size {
                width: kw.max(pb.width),
                height: (kh_box + out_box.height).max(pb.height),
            }
        }
        (None, Some(kh)) => {
            let kh_box = (kh - out_box.height).max(0.0);
            let kw_box = clamp_axis(kh_box * ratio, min_raw.width, max_raw.width);
            Size {
                width: (kw_box + out_box.width).max(pb.width),
                height: kh.max(pb.height),
            }
        }
        _ => Size {
            width: (rw + out_box.width).max(pb.width),
            height: (rh + out_box.height).max(pb.height),
        },
    };
    let mut output = LayoutOutput::from_outer_size(final_size);
    if let Some(baseline) = data.explicit_baseline {
        output.baselines = taffy::Baselines::from_first(Some(baseline));
    }
    Some(output)
}

fn clamp_axis(v: f32, lo: Option<f32>, hi: Option<f32>) -> f32 {
    let v = hi.map_or(v, |mx| v.min(mx));
    lo.map_or(v, |mn| v.max(mn))
}

/// CSS 2.1 §10.4 / CSS Sizing 4 constraint-violation table for replaced
/// elements with `width: auto`, `height: auto`, and an aspect ratio.
fn resolve_replaced_constraints(
    w0: f32,
    h0: f32,
    ratio: f32,
    min: Size<Option<f32>>,
    max: Size<Option<f32>>,
) -> (f32, f32) {
    let min_w = min.width;
    let min_h = min.height;
    let max_w = max.width.map(|hi| min_w.map_or(hi, |lo| hi.max(lo)));
    let max_h = max.height.map(|hi| min_h.map_or(hi, |lo| hi.max(lo)));

    let w_gt = max_w.is_some_and(|mx| w0 > mx);
    let w_lt = min_w.is_some_and(|mn| w0 < mn);
    let h_gt = max_h.is_some_and(|mx| h0 > mx);
    let h_lt = min_h.is_some_and(|mn| h0 < mn);

    match (w_gt, w_lt, h_gt, h_lt) {
        (true, _, false, false) => {
            let w = max_w.unwrap();
            (w, min_h.map_or(w / ratio, |mn| mn.max(w / ratio)))
        }
        (false, false, true, _) => {
            let h = max_h.unwrap();
            (min_w.map_or(h * ratio, |mn| mn.max(h * ratio)), h)
        }
        (_, true, false, false) => {
            let w = min_w.unwrap();
            (w, max_h.map_or(w / ratio, |mx| mx.min(w / ratio)))
        }
        (false, false, _, true) => {
            let h = min_h.unwrap();
            (max_w.map_or(h * ratio, |mx| mx.min(h * ratio)), h)
        }
        (true, _, true, _) => {
            let mw = max_w.unwrap();
            let mh = max_h.unwrap();
            if mw / w0 <= mh / h0 {
                (mw, min_h.map_or(mw / ratio, |mn| mn.max(mw / ratio)))
            } else {
                (min_w.map_or(mh * ratio, |mn| mn.max(mh * ratio)), mh)
            }
        }
        (_, true, _, true) => {
            let mnw = min_w.unwrap();
            let mnh = min_h.unwrap();
            if mnw / w0 <= mnh / h0 {
                (max_w.map_or(mnh * ratio, |mx| mx.min(mnh * ratio)), mnh)
            } else {
                (mnw, max_h.map_or(mnw / ratio, |mx| mx.min(mnw / ratio)))
            }
        }
        (_, true, true, _) => (min_w.unwrap(), max_h.unwrap()),
        (true, _, _, true) => (max_w.unwrap(), min_h.unwrap()),
        _ => (w0, h0),
    }
}
