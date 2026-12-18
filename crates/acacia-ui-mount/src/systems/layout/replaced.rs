use acacia_core::Entity;
use acacia_gpu::{RenderTextureRegistry, RuntimeTextureRegistry};
use acacia_loader::AssetServer;
use acacia_rhi::Handle;
use acacia_ui_core::UIVectorImage;
use acacia_ui_layout::{DirtyFlags, computed_to_taffy_with_scrollbar, establishes_fixed_containing_block};
use acacia_ui_paint::{UIImageMetrics, UIImageSource};
use acacia_ui_style::{ComputedStyle, Display, LengthPercentageAuto, PseudoElement, PseudoState};

use crate::element_image::{UIElementImage, UIElementImages};
use crate::mounted::{MountedDom, MountedUIInstance};

const DEFAULT_CANVAS_WIDTH: f32 = 300.0;
const DEFAULT_CANVAS_HEIGHT: f32 = 150.0;

pub(crate) fn is_replaced_node(view: MountedDom<'_>, idx: u32) -> bool {
    let Some(live) = view.live_node(idx) else {
        return false;
    };
    matches!(live.node().tag.as_str(), "img" | "video" | "svg" | "canvas")
        || live.state().image_source.is_some()
        || live.state().vector_image.is_some()
}

pub(crate) fn is_atomic_inline(view: MountedDom<'_>, idx: u32) -> bool {
    let Some(live) = view.live_node(idx) else {
        return false;
    };
    matches!(
        live.style().display,
        Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable
    ) || (live.style().display == Display::Inline && is_replaced_node(view, idx))
}

pub(crate) fn sync_node_taffy_style(state: &mut MountedUIInstance, idx: u32) {
    let (taffy_id, taffy_style, fixed_cb, top_layer) = {
        let view = state.view();
        let Some(live) = view.live_node(idx) else {
            return;
        };
        let Some(taffy_id) = live.state().taffy_node else {
            return;
        };
        let is_replaced = is_replaced_node(view, idx);
        let style = live.style();
        let scrollbar_style = state
            .parts
            .get_in_state(idx, PseudoElement::Scrollbar, PseudoState::empty());
        let mut taffy_style = computed_to_taffy_with_scrollbar(style, is_replaced, scrollbar_style);
        center_button_content(&live.node().tag, &mut taffy_style);
        if live.node().tag == "svg"
            && let Some([iw, ih]) = live.state().last_replaced_size
            && iw > 0.0
            && ih > 0.0
            && !view.children(idx).is_empty()
        {
            if taffy_style.aspect_ratio.is_none() {
                taffy_style.aspect_ratio = Some(iw / ih);
            }
            if matches!(style.width, LengthPercentageAuto::Auto) && matches!(style.height, LengthPercentageAuto::Auto) {
                taffy_style.size = taffy::Size {
                    width: taffy::Dimension::length(iw),
                    height: taffy::Dimension::length(ih),
                };
            }
        }
        let fixed_cb = establishes_fixed_containing_block(style);
        let top_layer = state.popups.is_open(idx);
        (taffy_id, taffy_style, fixed_cb, top_layer)
    };
    state.layout_tree.set_style(taffy_id, taffy_style);
    state
        .layout_tree
        .set_establishes_fixed_containing_block(taffy_id, fixed_cb);
    state.layout_tree.set_top_layer(taffy_id, top_layer);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_replaced_intrinsic_sizes(
    state: &mut MountedUIInstance,
    canvas: Entity,
    asset_server: Option<&AssetServer>,
    image_metrics: Option<&UIImageMetrics>,
    element_images: Option<&UIElementImages>,
    render_targets: Option<&RenderTextureRegistry>,
    textures: Option<&RuntimeTextureRegistry>,
) {
    let fallback_metrics = UIImageMetrics::default();
    let metrics = image_metrics.unwrap_or(&fallback_metrics);
    let mut cursor = 0u32;
    while let Some(idx) = state.next_live_index(cursor) {
        cursor = idx + 1;
        let next = {
            let view = state.view();
            let Some(live) = view.live_node(idx) else {
                continue;
            };
            if !is_replaced_node(view, idx) && live.state().last_replaced_size.is_none() {
                continue;
            }
            let element = state.identify(idx);
            let next = resolve_replaced_size(
                view,
                idx,
                canvas,
                element,
                asset_server,
                metrics,
                element_images,
                render_targets,
                textures,
            );
            if next == live.state().last_replaced_size {
                continue;
            }
            next
        };
        let (auto_sized, is_svg, taffy_node) = {
            let mut live = state.live_node_mut(idx).expect("live replaced node");
            live.state_mut().last_replaced_size = next;
            let style = live.style();
            let auto_sized =
                matches!(style.width, LengthPercentageAuto::Auto) || matches!(style.height, LengthPercentageAuto::Auto);
            (auto_sized, live.node().tag == "svg", live.state().taffy_node)
        };
        if auto_sized {
            if is_svg {
                sync_node_taffy_style(state, idx);
            }
            if let Some(mut live) = state.live_node_mut(idx) {
                live.mark_dirty(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
            }
            if let Some(taffy_id) = taffy_node {
                state.layout_tree.mark_dirty(taffy_id, DirtyFlags::LAYOUT_DIRTY);
            }
            if state.inline_layout.box_owner.contains_key(&idx) {
                state.inline_layout.invalidate_inputs(idx);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_replaced_size(
    view: MountedDom<'_>,
    idx: u32,
    canvas: Entity,
    element: crate::UIElementId,
    asset_server: Option<&AssetServer>,
    metrics: &UIImageMetrics,
    element_images: Option<&UIElementImages>,
    render_targets: Option<&RenderTextureRegistry>,
    textures: Option<&RuntimeTextureRegistry>,
) -> Option<[f32; 2]> {
    let live = view.live_node(idx)?;
    let node = live.state();
    let size = if let Some(source) = node.image_source.as_ref() {
        match source {
            UIImageSource::Asset(key) => metrics.resolve_asset_size(asset_server, key),
            UIImageSource::Dynamic(_) => metrics
                .source_size(source)
                .or_else(|| element_image_size(canvas, element, element_images, render_targets, textures)),
        }
    } else {
        match live.node().tag.as_str() {
            "img" => {
                let vector_size = node
                    .vector_image
                    .as_deref()
                    .and_then(|v| v.drawing.as_ref())
                    .map(|d| d.size)
                    .or_else(|| vector_size_by_key(asset_server, view.value(idx, "src")?));
                vector_size.or_else(|| {
                    let key = view.value(idx, "src").filter(|k| !k.is_empty())?;
                    metrics.resolve_asset_size(asset_server, key)
                })
            }
            "video" => {
                let key = view
                    .value(idx, "poster")
                    .or_else(|| view.value(idx, "src"))
                    .filter(|k| !k.is_empty())?;
                metrics.resolve_asset_size(asset_server, key)
            }
            "svg" => node
                .vector_image
                .as_deref()
                .and_then(|v| v.drawing.as_ref())
                .map(|d| d.size)
                .or_else(|| {
                    view.value(idx, "src")
                        .and_then(|key| vector_size_by_key(asset_server, key))
                })
                .or_else(|| crate::mounted::svg_shape::svg_intrinsic_size(view, idx)),
            "canvas" => Some(canvas_intrinsic_size(view, idx)),
            _ => None,
        }
    }?;
    (size[0].is_finite() && size[0] > 0.0 && size[1].is_finite() && size[1] > 0.0).then_some(size)
}

/// HTML Living Standard §4.12.5: `<canvas>` intrinsic width/height default to
/// 300×150 and parse HTML `width`/`height` as non-negative integers.
fn canvas_intrinsic_size(view: MountedDom<'_>, idx: u32) -> [f32; 2] {
    let w = view
        .value(idx, "width")
        .and_then(parse_html_non_negative_int)
        .unwrap_or(DEFAULT_CANVAS_WIDTH);
    let h = view
        .value(idx, "height")
        .and_then(parse_html_non_negative_int)
        .unwrap_or(DEFAULT_CANVAS_HEIGHT);
    [w, h]
}

fn parse_html_non_negative_int(raw: &str) -> Option<f32> {
    let trimmed = raw.trim_start_matches(['\t', '\n', '\x0C', '\r', ' ']);
    let digits_start = trimmed.strip_prefix('+').unwrap_or(trimmed);
    let digit_count = digits_start.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_count == 0 {
        return None;
    }
    digits_start[..digit_count].parse::<u32>().ok().map(|v| v as f32)
}

fn vector_size_by_key(asset_server: Option<&AssetServer>, key: &str) -> Option<[f32; 2]> {
    if key.is_empty() {
        return None;
    }
    let server = asset_server?;
    let id = server.key_to_id(key)?;
    let drawing = server.get_handle::<UIVectorImage>(id)?.get()?;
    Some(drawing.size)
}

fn element_image_size(
    canvas: Entity,
    element: crate::UIElementId,
    element_images: Option<&UIElementImages>,
    render_targets: Option<&RenderTextureRegistry>,
    textures: Option<&RuntimeTextureRegistry>,
) -> Option<[f32; 2]> {
    match element_images?.image(canvas, element)? {
        UIElementImage::RenderTexture(bits) => {
            let handle = Handle::from_bits(bits)?;
            let target = render_targets?.get(handle)?;
            Some([target.width as f32, target.height as f32])
        }
        UIElementImage::Texture(bits) => {
            let handle = Handle::from_bits(bits)?;
            let texture = textures?.get(handle)?;
            Some([texture.width as f32, texture.height as f32])
        }
    }
}

/// A non-flex, non-grid `<button>` centres its content vertically, as the web
/// does (HTML § 15.5.4): its box lays out as a column whose one item, the
/// anonymous content box, sits in the middle of whatever height the button has
/// and never above its top edge.
pub(crate) fn center_button_content(tag: &str, style: &mut taffy::Style) {
    if tag == "button" && style.display == taffy::Display::Block {
        style.display = taffy::Display::Flex;
        style.flex_direction = taffy::FlexDirection::Column;
        style.justify_content = taffy::AlignContent::SAFE_CENTER;
    }
}

/// The content size of a text `<input>`: 20 characters wide, the HTML default
/// `size` (§ 4.10.5.1.2), and one line tall. No package declares the `size`
/// attribute, so the default is the only size an input has.
pub(crate) fn text_field_size(view: MountedDom<'_>, idx: u32) -> Option<taffy::Size<f32>> {
    use crate::systems::controls::{ControlKind, control_kind};

    if view.node(idx).tag != "input" || control_kind(view, idx) != Some(ControlKind::TextInput) {
        return None;
    }
    let style = view.style(idx);
    Some(taffy::Size {
        width: 20.0 * view.character_width(style, style.font_size),
        height: view.line_height(style, style.font_size),
    })
}

pub(crate) fn measure_replaced_size(
    style: &ComputedStyle,
    [nw, nh]: [f32; 2],
    known: taffy::Size<Option<f32>>,
    available: taffy::Size<taffy::AvailableSpace>,
) -> taffy::Size<f32> {
    let ratio = style
        .aspect_ratio
        .filter(|r| r.is_finite() && *r > 0.0)
        .unwrap_or(nw / nh);
    let spec_w = known.width.or_else(|| {
        (!matches!(style.width, LengthPercentageAuto::Auto))
            .then(|| available.width.into_option())
            .flatten()
    });
    let spec_h = known.height.or_else(|| {
        (!matches!(style.height, LengthPercentageAuto::Auto))
            .then(|| available.height.into_option())
            .flatten()
    });
    match (spec_w, spec_h) {
        (Some(w), Some(h)) => taffy::Size {
            width: w.max(0.0),
            height: h.max(0.0),
        },
        (Some(w), None) => taffy::Size {
            width: w.max(0.0),
            height: (w / ratio).max(0.0),
        },
        (None, Some(h)) => taffy::Size {
            width: (h * ratio).max(0.0),
            height: h.max(0.0),
        },
        (None, None) => {
            let (mut w, mut h) = (nw, nh);
            if !matches!(style.max_width, LengthPercentageAuto::Auto | LengthPercentageAuto::None)
                && let Some(max_w) = available.width.into_option()
                && w > max_w
            {
                w = max_w.max(0.0);
                h = (w / ratio).max(0.0);
            }
            if !matches!(
                style.max_height,
                LengthPercentageAuto::Auto | LengthPercentageAuto::None
            ) && let Some(max_h) = available.height.into_option()
                && h > max_h
            {
                h = max_h.max(0.0);
                w = (h * ratio).max(0.0);
            }
            if let Some(min_w) = resolve_min_bound(&style.min_width, available.width)
                && w < min_w
            {
                w = min_w.max(0.0);
                h = (w / ratio).max(0.0);
            }
            if let Some(min_h) = resolve_min_bound(&style.min_height, available.height)
                && h < min_h
            {
                h = min_h.max(0.0);
                w = (h * ratio).max(0.0);
            }
            taffy::Size {
                width: w.max(0.0),
                height: h.max(0.0),
            }
        }
    }
}

fn resolve_min_bound(value: &LengthPercentageAuto, available: taffy::AvailableSpace) -> Option<f32> {
    match value {
        LengthPercentageAuto::Px(v) => Some(*v),
        LengthPercentageAuto::Percent(p) => available.into_option().map(|basis| basis * p / 100.0),
        LengthPercentageAuto::Calc(id) => available.into_option().map(|basis| id.evaluate(basis)),
        _ => None,
    }
}
