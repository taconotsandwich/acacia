use acacia_core::Entity;
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_ecs::World;
use acacia_gpu::{RuntimeRenderTextureRegistry, RuntimeTextureRegistry};
use acacia_loader::AssetServer;
use acacia_rhi::Handle;
use acacia_text::{FontSystem, PreparedText, TextAttributes, TextShaper};
use acacia_ui_core::UIVectorImage;
use acacia_ui_layout::{DirtyFlags, computed_to_taffy_for_element, establishes_fixed_containing_block};
use acacia_ui_paint::{UIImageMetrics, UIImageSource};
use acacia_ui_style::{
    BoxSizing, ComputedStyle, Display, GeneratedContent, LengthPercentage, LengthPercentageAuto, PseudoElement,
};

use crate::components::UILayoutState;
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order};
use crate::element_image::UIElementImages;
use crate::mounted::MountedUIInstance;

const DEFAULT_CANVAS_WIDTH: f32 = 300.0;
const DEFAULT_CANVAS_HEIGHT: f32 = 150.0;
const DEFAULT_TEXT_INPUT_COLS: u32 = 20;
const DEFAULT_TEXTAREA_COLS: u32 = 20;
const DEFAULT_TEXTAREA_ROWS: u32 = 2;
/// Horizontal room reserved inside `<select>` for its `::picker-icon` arrow.
const SELECT_ARROW_RESERVE: f32 = 16.0;

pub(crate) fn is_replaced_node(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    let Some(layout) = view.layout_component(idx) else {
        return false;
    };
    matches!(view.tag(idx), "img" | "video" | "svg" | "canvas")
        || layout.image_source.is_some()
        || layout.vector_image.is_some()
}

pub(crate) fn is_atomic_inline(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    let Some(style) = view.try_style(idx) else {
        return false;
    };
    matches!(
        style.display,
        Display::InlineBlock | Display::InlineFlex | Display::InlineGrid | Display::InlineTable
    ) || (style.display == Display::Inline && is_replaced_node(view, idx))
}

pub(crate) fn sync_node_taffy_style(views: &UIWorldViews<'_>, state: &mut MountedUIInstance, idx: Entity) {
    let (taffy_id, taffy_style, fixed_cb, top_layer) = {
        let view = views.tree(state);
        let Some(layout) = view.layout_component(idx) else {
            return;
        };
        let Some(taffy_id) = layout.taffy_node else {
            return;
        };
        let is_replaced = is_replaced_node(view, idx);
        let style = view.style(idx);
        let mut taffy_style = computed_to_taffy_for_element(style, is_replaced);
        let tag = view.tag(idx);
        center_button_content(tag, &mut taffy_style);
        if tag == "svg"
            && let Some([iw, ih]) = layout.last_replaced_size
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
        if let Some([cw, ch]) = layout.last_control_size {
            let (ew, eh) = if style.box_sizing == BoxSizing::BorderBox {
                control_border_padding_px(style)
            } else {
                (0.0, 0.0)
            };
            if matches!(style.width, LengthPercentageAuto::Auto) {
                taffy_style.size.width = taffy::Dimension::length(cw + ew);
            }
            if matches!(style.height, LengthPercentageAuto::Auto) {
                taffy_style.size.height = taffy::Dimension::length(ch + eh);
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

pub(crate) fn sync_replaced_intrinsic_sizes(world: &mut World, state: &mut MountedUIInstance, canvas: Entity) {
    struct ReplacedSizeUpdate {
        entity: Entity,
        size: Option<[f32; 2]>,
        auto_sized: bool,
        is_svg: bool,
        taffy_node: Option<taffy::NodeId>,
    }

    let nodes = collect_pre_order(world, state.root());
    let updates: Vec<ReplacedSizeUpdate> = {
        let resources = world.resources();
        let asset_server = resources.borrow::<AssetServer>();
        let image_metrics = resources.borrow::<UIImageMetrics>();
        let element_images = resources.borrow::<UIElementImages>();
        let render_targets = resources.borrow::<RuntimeRenderTextureRegistry>();
        let textures = resources.borrow::<RuntimeTextureRegistry>();
        let fallback_metrics = UIImageMetrics::default();
        let metrics = image_metrics.as_deref().unwrap_or(&fallback_metrics);
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        nodes
            .into_iter()
            .filter_map(|idx| {
                let layout = view.layout_component(idx)?;
                if !is_replaced_node(view, idx) && layout.last_replaced_size.is_none() {
                    return None;
                }
                let next = resolve_replaced_size(
                    view,
                    idx,
                    canvas,
                    asset_server.as_deref(),
                    metrics,
                    element_images.as_deref(),
                    render_targets.as_deref(),
                    textures.as_deref(),
                );
                if next == layout.last_replaced_size {
                    return None;
                }
                let style = view.style(idx);
                let auto_sized = matches!(style.width, LengthPercentageAuto::Auto)
                    || matches!(style.height, LengthPercentageAuto::Auto);
                Some(ReplacedSizeUpdate {
                    entity: idx,
                    size: next,
                    auto_sized,
                    is_svg: view.tag(idx) == "svg",
                    taffy_node: layout.taffy_node,
                })
            })
            .collect()
    };

    for update in &updates {
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(update.entity) {
            layout.last_replaced_size = update.size;
        }
    }
    if updates.iter().any(|update| update.auto_sized && update.is_svg) {
        let views = UIWorldViews::new(world);
        for update in updates.iter().filter(|update| update.auto_sized && update.is_svg) {
            sync_node_taffy_style(&views, state, update.entity);
        }
    }
    for ReplacedSizeUpdate {
        entity: idx,
        auto_sized,
        taffy_node,
        ..
    } in updates
    {
        if auto_sized {
            state.mark_dirty_slot(world, idx, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
            if let Some(taffy_id) = taffy_node {
                state.layout_tree.mark_dirty(taffy_id);
            }
            if state.inline_layout.box_owner.contains_key(&idx) {
                state.inline_layout.invalidate_inputs(idx);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_replaced_size(
    view: UITreeView<'_, '_>,
    idx: Entity,
    canvas: Entity,
    asset_server: Option<&AssetServer>,
    metrics: &UIImageMetrics,
    element_images: Option<&UIElementImages>,
    render_targets: Option<&RuntimeRenderTextureRegistry>,
    textures: Option<&RuntimeTextureRegistry>,
) -> Option<[f32; 2]> {
    let node = view.layout_component(idx)?;
    let size = if let Some(source) = node.image_source.as_ref() {
        match source {
            UIImageSource::Key(key) => metrics.resolve_asset_size(asset_server, key),
            UIImageSource::Id(id) => metrics.resolve_id_size(asset_server, *id),
            UIImageSource::Dynamic(_) => metrics
                .source_size(source)
                .or_else(|| element_image_size(canvas, idx, element_images, render_targets, textures)),
        }
    } else {
        match view.tag(idx) {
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

fn canvas_intrinsic_size(view: UITreeView<'_, '_>, idx: Entity) -> [f32; 2] {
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
    element: Entity,
    element_images: Option<&UIElementImages>,
    render_targets: Option<&RuntimeRenderTextureRegistry>,
    textures: Option<&RuntimeTextureRegistry>,
) -> Option<[f32; 2]> {
    match texture_ref_parts(element_images?.image(canvas, element)?.texture()?) {
        TextureRefParts::RuntimeRenderTexture(bits) => {
            let handle = Handle::from_bits(bits)?;
            let target = render_targets?.get(handle)?;
            Some([target.width as f32, target.height as f32])
        }
        TextureRefParts::RuntimeTexture(bits) => {
            let handle = Handle::from_bits(bits)?;
            let texture = textures?.get(handle)?;
            Some([texture.width as f32, texture.height as f32])
        }
        TextureRefParts::Nil | TextureRefParts::Texture(_) | TextureRefParts::RenderTexture(_) => None,
    }
}

pub(crate) fn center_button_content(tag: &str, style: &mut taffy::Style) {
    if tag == "button" && style.display == taffy::Display::Block {
        style.display = taffy::Display::Flex;
        style.flex_direction = taffy::FlexDirection::Column;
        style.justify_content = taffy::AlignContent::SAFE_CENTER;
    }
}

pub(crate) fn text_field_size(view: UITreeView<'_, '_>, idx: Entity) -> Option<taffy::Size<f32>> {
    use crate::systems::controls::{ControlKind, control_kind};

    if control_kind(view, idx) != Some(ControlKind::TextInput) {
        return None;
    }
    let style = view.style(idx);
    let ch = view.character_width(style, style.font_size);
    let lh = view.line_height(style, style.font_size);
    match view.tag(idx) {
        "input" => {
            let cols = view
                .value(idx, "size")
                .and_then(parse_html_positive_int)
                .unwrap_or(DEFAULT_TEXT_INPUT_COLS);
            Some(taffy::Size {
                width: cols as f32 * ch,
                height: lh,
            })
        }
        "textarea" => {
            let cols = view
                .value(idx, "cols")
                .and_then(parse_html_positive_int)
                .unwrap_or(DEFAULT_TEXTAREA_COLS);
            let rows = view
                .value(idx, "rows")
                .and_then(parse_html_positive_int)
                .unwrap_or(DEFAULT_TEXTAREA_ROWS);
            Some(taffy::Size {
                width: cols as f32 * ch,
                height: rows as f32 * lh,
            })
        }
        _ => None,
    }
}

pub(crate) fn sync_control_intrinsic_sizes(
    world: &mut World,
    state: &mut MountedUIInstance,
    mut font_system: Option<&mut FontSystem>,
) {
    let nodes = collect_pre_order(world, state.root());
    let updates: Vec<(Entity, Option<[f32; 2]>)> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        nodes
            .into_iter()
            .filter_map(|idx| {
                let layout = view.layout_component(idx)?;
                let desired = match view.tag(idx) {
                    "select" if crate::systems::controls::select::button(view, idx).is_none() => {
                        Some(select_intrinsic_size(view, idx, font_system.as_deref_mut()))
                    }
                    "textarea" if !view.children(idx).is_empty() => {
                        text_field_size(view, idx).map(|size| [size.width, size.height])
                    }
                    _ => None,
                };
                (desired != layout.last_control_size).then_some((idx, desired))
            })
            .collect()
    };
    if updates.is_empty() {
        return;
    }
    for &(idx, next) in &updates {
        if let Some(mut layout) = world.get_component_mut::<UILayoutState>(idx) {
            layout.last_control_size = next;
        }
    }
    let views = UIWorldViews::new(world);
    for (idx, _) in updates {
        sync_node_taffy_style(&views, state, idx);
    }
}

fn select_intrinsic_size(view: UITreeView<'_, '_>, idx: Entity, font_system: Option<&mut FontSystem>) -> [f32; 2] {
    let style = view.style(idx);
    let line_height = view.line_height(style, style.font_size);
    let options = crate::systems::controls::select::options(view, idx);
    let labels: Vec<String> = if options.is_empty() {
        let display = crate::systems::controls::select::display(view, idx);
        if display.is_empty() { Vec::new() } else { vec![display] }
    } else {
        options
            .into_iter()
            .map(|opt| crate::systems::controls::select::label(view, opt))
            .collect()
    };
    let mut max_label_w = 0.0f32;
    if let Some(fonts) = font_system {
        let attributes = TextAttributes {
            family: (style.font_family != "sans-serif").then_some(style.font_family.as_str()),
            weight: Some(style.font_weight),
            style: super::font_style(style),
            ..Default::default()
        };
        for label in &labels {
            if label.is_empty() {
                continue;
            }
            let mut shaper = TextShaper::new(fonts, style.font_size, line_height);
            let shaped = shaper.shape(fonts, &PreparedText::verbatim(label), attributes, f32::INFINITY);
            max_label_w = max_label_w.max(shaped.width);
        }
    } else {
        let ch = view.character_width(style, style.font_size);
        for label in &labels {
            max_label_w = max_label_w.max(label.chars().count() as f32 * ch);
        }
    }
    let icon = view.part_style(idx, PseudoElement::PickerIcon).unwrap_or(style);
    let arrow = if matches!(icon.content, GeneratedContent::None) {
        0.0
    } else {
        SELECT_ARROW_RESERVE
    };
    [max_label_w + arrow, line_height]
}

fn control_border_padding_px(style: &ComputedStyle) -> (f32, f32) {
    let px = |lp: LengthPercentage| match lp {
        LengthPercentage::Px(v) => v,
        _ => 0.0,
    };
    let border = |lp: LengthPercentage, bs: acacia_ui_style::BorderStyle| if bs.draws() { px(lp) } else { 0.0 };
    let h = px(style.padding.left)
        + px(style.padding.right)
        + border(style.border_width.left, style.border_style.left)
        + border(style.border_width.right, style.border_style.right);
    let v = px(style.padding.top)
        + px(style.padding.bottom)
        + border(style.border_width.top, style.border_style.top)
        + border(style.border_width.bottom, style.border_style.bottom);
    (h, v)
}

fn parse_html_positive_int(raw: &str) -> Option<u32> {
    let trimmed = raw.trim_start_matches(['\t', '\n', '\x0C', '\r', ' ']);
    let digits_start = trimmed.strip_prefix('+').unwrap_or(trimmed);
    let digit_count = digits_start.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_count == 0 {
        return None;
    }
    digits_start[..digit_count].parse::<u32>().ok().filter(|&v| v > 0)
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
