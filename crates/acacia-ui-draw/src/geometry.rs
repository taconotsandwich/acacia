use acacia_text::RangeClass;
use acacia_ui_style::{FilterOp, TextShadow};

use super::decoration::Rules;
use super::glyphs::{Ink, LineOrigin, push_line_glyphs, push_line_shadow, range_class};
use super::*;

#[derive(Clone, Copy)]
pub(super) enum TextPositioning {
    Flow,
    Positioned,
}

/// The run of an element's text that is selected, and the colour a
/// `::selection` rule said to draw it in.
///
/// The range is in the bytes of the text that was shaped, which for a field is
/// the text it displays rather than the text it holds. Only a rule that
/// declared a `color` produces one of these: with nothing declared the
/// selected glyphs are the same colour as the rest, so there is no second run
/// to draw.
#[derive(Clone)]
pub(super) struct SelectedRun {
    pub(super) range: std::ops::Range<usize>,
    pub(super) color: Color,
}

/// The pixels an element presents as its own content, rather than as a
/// backdrop behind its children.
///
/// Two things reach paint this way and are the same thing to it: the surface a
/// package attached to the element, and the catalog image an `<img>` names in
/// `src`. Both are replaced content, so both are fitted by `object-fit` and
/// `object-position` and both paint over whatever the element's background
/// longhands drew.
#[derive(Clone, Copy, Default)]
pub(super) enum ReplacedImage<'a> {
    /// The surface a package attached to this element.
    Package(&'a UIImageSource, Option<UIImagePlacement>),
    /// The catalog image key an `<img>` element names.
    Asset(&'a str),
    /// The element presents no pixels of its own.
    #[default]
    None,
}

/// Emit geometry for a single DOM node with an explicit opacity override.
///
/// Used by compositor layer promotion to emit geometry at opacity=1.0 so the
/// cache stores opacity-neutral instances that can be cheaply adjusted each
/// frame.
///
/// `text_color` overrides the computed `color` for this node's glyphs only. It
/// carries the muted colour of a control's derived placeholder, which paints
/// through this one text path rather than a parallel one.
/// `replaced` is the element's own content, painted over its background.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_node_geometry_with_opacity(
    style: &ComputedStyle,
    layout: &acacia_core::Rect,
    cb_width: f32,
    shaped: Option<&ShapedText>,
    opacity: f32,
    text_positioning: TextPositioning,
    text_color: Option<Color>,
    replaced: ReplacedImage<'_>,
    selected: Option<&SelectedRun>,
) -> NodeGeometry {
    let mut geo = NodeGeometry {
        cb_width,
        ..NodeGeometry::default()
    };
    let outer_elliptical = constrained_elliptical_corner_radii(style, layout.width(), layout.height());
    let corner_radii = scalar_corner_radii(outer_elliptical);
    let shadow_corner_radius = corner_radii[0];

    // CSS lists the frontmost shadow first; draw back-to-front.
    for shadow in style.box_shadow.iter().rev() {
        if shadow.inset {
            continue;
        }
        let sc = shadow.color.resolve(style.color);
        let shape_width = layout.width() + 2.0 * shadow.spread_radius;
        let shape_height = layout.height() + 2.0 * shadow.spread_radius;
        if shape_width <= 0.0 || shape_height <= 0.0 {
            continue;
        }
        // Gaussian blur falls off cleanly by 3 * sigma = 1.5 * blur_radius.
        let expand = shadow.spread_radius + 1.5 * shadow.blur_radius.max(0.0);
        let sx = layout.x() + shadow.offset_x - expand;
        let sy = layout.y() + shadow.offset_y - expand;
        let sw = layout.width() + 2.0 * expand;
        let sh = layout.height() + 2.0 * expand;
        geo.shadows.push(UIShadowInstance {
            position: [sx, sy],
            size: [sw, sh],
            color: srgb_rgba(sc, opacity),
            corner_radius: spread_shadow_radius(shadow_corner_radius, shadow.spread_radius)
                .min(shape_width * 0.5)
                .min(shape_height * 0.5),
            blur_radius: shadow.blur_radius,
            inset: 0.0,
            _padding: 0.0,
        });
    }

    // Background: colour paints inside the bottom-most layer's `background-clip`,
    // while layers resolve positioning/sizing against their own `background-origin`
    // and clip to their own `background-clip`, painting back-to-front.
    let background_clip = background_paint_box(style, layout, cb_width);
    let background_paints = background_clip.rect.width() > 0.0 && background_clip.rect.height() > 0.0;
    let bg = style.background_color;
    if bg.a() > 0.0 && background_paints {
        geo.rects.push(UIRectInstance::fill(
            [background_clip.rect.x(), background_clip.rect.y()],
            [background_clip.rect.width(), background_clip.rect.height()],
            srgb_rgba(bg, opacity),
            background_clip.corner_radii,
        ));
    }

    let sampler = ui_image_sampler(style.image_rendering);
    emit_background_layers(&mut geo, style, layout, cb_width, opacity, sampler);

    // Replaced content (`<img>` or package surface), framed in content-box.
    let content_box = content_paint_box(style, layout, cb_width);
    let replaced_source = match replaced {
        ReplacedImage::Package(source, _) => Some(source.clone()),
        ReplacedImage::Asset(key) if !key.is_empty() => Some(UIImageSource::Key(key.to_owned())),
        ReplacedImage::Asset(_) | ReplacedImage::None => None,
    };
    if let (true, Some(source)) = (
        content_box.rect.width() > 0.0 && content_box.rect.height() > 0.0,
        replaced_source,
    ) {
        geo.images.push(UIImageInstance {
            source,
            instance: image_quad(&content_box.rect, opacity),
            placement: match replaced {
                ReplacedImage::Package(_, Some(placement)) => placement,
                _ => UIImagePlacement::Object(ui_object_image_layout(style)),
            },
            sampler,
        });
    }

    // Borders
    emit_borders_to_geo(
        style,
        layout.x(),
        layout.y(),
        layout.width(),
        layout.height(),
        cb_width,
        opacity,
        corner_radii,
        &mut geo.rects,
        &mut geo.rect_borders,
    );

    // Border image (nine-slice). Painted over the background and supplants the
    // border-style border.
    if !style.border_image.source.is_empty() && layout.width() > 0.0 && layout.height() > 0.0 {
        let ns = build_nine_slice(
            &style.border_image,
            style,
            layout.x(),
            layout.y(),
            layout.width(),
            layout.height(),
            opacity,
        );
        geo.nine_slices.push(ns);
    }

    push_outline(style, layout, opacity, outer_elliptical, &mut geo.outline_rects);

    // Inset box shadows (rendered inside padding-box, after backgrounds & before borders).
    let pad_box = padding_paint_box(style, layout, cb_width);
    if pad_box.rect.width() > 0.0 && pad_box.rect.height() > 0.0 {
        for shadow in style.box_shadow.iter().rev() {
            if !shadow.inset {
                continue;
            }
            geo.shadows.push(UIShadowInstance {
                position: [pad_box.rect.x(), pad_box.rect.y()],
                size: [pad_box.rect.width(), pad_box.rect.height()],
                color: srgb_rgba(shadow.color.resolve(style.color), opacity),
                corner_radius: pad_box.corner_radii[0],
                blur_radius: shadow.blur_radius,
                inset: 1.0,
                _padding: 0.0,
            });
        }
    }

    if let Some(shaped) = shaped {
        append_shaped_text(
            &mut geo,
            style,
            layout,
            shaped,
            opacity,
            text_positioning,
            text_color.unwrap_or(style.color),
            selected,
        );
    }

    geo
}

fn shadow_extra_for_box(
    style: &ComputedStyle,
    border_box: [f32; 4],
    cb_width: f32,
    shadow: &acacia_ui_style::BoxShadow,
) -> acacia_ui_paint::UIShadowExtra {
    let border_rect = acacia_core::engine::rect(border_box[0], border_box[1], border_box[2], border_box[3]);
    let border_radii = constrained_corner_radii(style, border_box[2], border_box[3]);
    if !shadow.inset {
        let shape_w = (border_box[2] + 2.0 * shadow.spread_radius).max(0.0);
        let shape_h = (border_box[3] + 2.0 * shadow.spread_radius).max(0.0);
        let shadow_radii = border_radii.map(|r| {
            spread_shadow_radius(r, shadow.spread_radius)
                .min(0.5 * shape_w)
                .min(0.5 * shape_h)
        });
        acacia_ui_paint::UIShadowExtra {
            shape_rect: [
                border_box[0] + shadow.offset_x - shadow.spread_radius,
                border_box[1] + shadow.offset_y - shadow.spread_radius,
                shape_w,
                shape_h,
            ],
            shadow_radii,
            clip_rect: border_box,
            clip_radii: border_radii,
        }
    } else {
        let pad_box = padding_paint_box(style, &border_rect, cb_width);
        let pad_rect = [
            pad_box.rect.x(),
            pad_box.rect.y(),
            pad_box.rect.width(),
            pad_box.rect.height(),
        ];
        shadow_extra_for_inset_pad(pad_rect, pad_box.corner_radii, shadow)
    }
}

fn shadow_extra_for_inset_pad(
    pad_rect: [f32; 4],
    pad_radii: [f32; 4],
    shadow: &acacia_ui_style::BoxShadow,
) -> acacia_ui_paint::UIShadowExtra {
    let open_w = (pad_rect[2] - 2.0 * shadow.spread_radius).max(0.0);
    let open_h = (pad_rect[3] - 2.0 * shadow.spread_radius).max(0.0);
    let shadow_radii = pad_radii.map(|r| {
        spread_shadow_radius(r, -shadow.spread_radius)
            .min(0.5 * open_w)
            .min(0.5 * open_h)
    });
    acacia_ui_paint::UIShadowExtra {
        shape_rect: [
            pad_rect[0] + shadow.offset_x + shadow.spread_radius,
            pad_rect[1] + shadow.offset_y + shadow.spread_radius,
            open_w,
            open_h,
        ],
        shadow_radii,
        clip_rect: pad_rect,
        clip_radii: pad_radii,
    }
}

fn shadow_extras_for_replay(
    style: &ComputedStyle,
    layout: &acacia_core::Rect,
    cb_width: f32,
    shadows: &[UIShadowInstance],
) -> Vec<Option<acacia_ui_paint::UIShadowExtra>> {
    if shadows.is_empty() || style.box_shadow.is_empty() {
        return vec![None; shadows.len()];
    }
    let border_box = [layout.x(), layout.y(), layout.width(), layout.height()];
    let pad_box = padding_paint_box(style, layout, cb_width);

    let active_outset: Vec<&acacia_ui_style::BoxShadow> = style
        .box_shadow
        .iter()
        .rev()
        .filter(|s| {
            !s.inset && layout.width() + 2.0 * s.spread_radius > 0.0 && layout.height() + 2.0 * s.spread_radius > 0.0
        })
        .collect();
    let active_inset: Vec<&acacia_ui_style::BoxShadow> = if pad_box.rect.width() > 0.0 && pad_box.rect.height() > 0.0 {
        style.box_shadow.iter().rev().filter(|s| s.inset).collect()
    } else {
        Vec::new()
    };

    if shadows.len() == active_outset.len() + active_inset.len() {
        return active_outset
            .into_iter()
            .chain(active_inset)
            .map(|spec| Some(shadow_extra_for_box(style, border_box, cb_width, spec)))
            .collect();
    }

    let outset_specs: Vec<&acacia_ui_style::BoxShadow> = style.box_shadow.iter().rev().filter(|s| !s.inset).collect();
    let inset_specs: Vec<&acacia_ui_style::BoxShadow> = style.box_shadow.iter().rev().filter(|s| s.inset).collect();
    let mut outset_idx = 0usize;
    let mut inset_idx = 0usize;
    shadows
        .iter()
        .map(|s| {
            if s.inset <= 0.5 && !outset_specs.is_empty() {
                let spec = outset_specs[outset_idx % outset_specs.len()];
                outset_idx += 1;
                let expand = spec.spread_radius + 1.5 * spec.blur_radius.max(0.0);
                let recovered = [
                    s.position[0] - spec.offset_x + expand,
                    s.position[1] - spec.offset_y + expand,
                    (s.size[0] - 2.0 * expand).max(0.0),
                    (s.size[1] - 2.0 * expand).max(0.0),
                ];
                Some(shadow_extra_for_box(style, recovered, cb_width, spec))
            } else if s.inset > 0.5 && !inset_specs.is_empty() {
                let spec = inset_specs[inset_idx % inset_specs.len()];
                inset_idx += 1;
                let pad = [s.position[0], s.position[1], s.size[0], s.size[1]];
                let pad_radii = constrained_corner_radii(style, pad[2], pad[3]);
                Some(shadow_extra_for_inset_pad(pad, pad_radii, spec))
            } else {
                None
            }
        })
        .collect()
}

fn spread_shadow_radius(radius: f32, spread: f32) -> f32 {
    // CSS Backgrounds 3, shadow shape: small corners approach sharp corners
    // continuously as the authored radius approaches zero.
    let adjustment = if radius < spread {
        spread * (1.0 + (radius / spread - 1.0).powi(3))
    } else {
        spread
    };
    (radius + adjustment).max(0.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn append_shaped_text(
    geo: &mut NodeGeometry,
    style: &ComputedStyle,
    layout: &acacia_core::Rect,
    shaped: &ShapedText,
    opacity: f32,
    positioning: TextPositioning,
    color: Color,
    selected: Option<&SelectedRun>,
) {
    let text_sampler = if shaped.raster_mode == acacia_text::GlyphRasterMode::Pixel {
        UIImageSampler::Pixelated
    } else {
        UIImageSampler::Smooth
    };
    let text_offset_x = |line: &acacia_text::ShapedLine| match positioning {
        TextPositioning::Flow => line_text_offset_x(style.text_align, layout.width(), shaped_line_width(line)),
        TextPositioning::Positioned => 0.0,
    };
    // A blurred shadow is the drop shadow of the glyphs, drawn beneath them
    // by the effect a layer of their own is composited through. When any
    // foreground glyph is translucent or transparent, a DropShadow over the
    // foreground layer would fade or erase the shadow; instead, emit opaque
    // shifted shadow casters into their own blurred layer before the glyphs.
    let blurred = style.text_shadow.blurred();
    if blurred.is_none()
        && let TextShadow::Offset {
            x,
            y,
            color: shadow_color,
            ..
        } = style.text_shadow
    {
        // Every line's hard shadow goes in before any line's glyphs, so a
        // shadow cast down onto the next line stays behind that line's text.
        let shadow = srgb_rgba(shadow_color.resolve(color), opacity);
        for line in &shaped.lines {
            let origin = LineOrigin {
                x: layout.x() + text_offset_x(line) + x,
                y: layout.y() + y,
                baseline: layout.y() + line.y + y,
                sampler: text_sampler,
            };
            push_line_shadow(geo, style, line, origin, shadow);
        }
    }
    let all_opaque = all_foreground_glyphs_opaque(&shaped.lines, style, opacity, color, &shaped.ranges, selected);
    if let Some(shadow) = blurred
        && !all_opaque
    {
        let shadow_rgba = srgb_rgba(shadow.color.resolve(color), opacity);
        if shadow_rgba[3] > 0.0 {
            let caster_color = [shadow_rgba[0], shadow_rgba[1], shadow_rgba[2], 1.0];
            let shadow_first = geo.text.len();
            for line in &shaped.lines {
                let origin = LineOrigin {
                    x: layout.x() + text_offset_x(line) + shadow.offset_x,
                    y: layout.y() + shadow.offset_y,
                    baseline: layout.y() + line.y + shadow.offset_y,
                    sampler: text_sampler,
                };
                push_line_shadow(geo, style, line, origin, caster_color);
            }
            if shadow_first < geo.text.len() {
                let deviation = shadow.deviation();
                let mut effects = vec![UIEffect::Blur(deviation)];
                if shadow_rgba[3] < 1.0 - f32::EPSILON {
                    effects.push(UIEffect::ColorMatrix(UIColorMatrix::opacity(shadow_rgba[3])));
                }
                geo.text_effects.push(TextEffect {
                    glyphs: shadow_first..geo.text.len(),
                    reach: FilterOp::Blur(deviation).reach(),
                    effects,
                    shadow_only: true,
                });
            }
        }
    }
    let first_glyph = geo.text.len();
    for line in &shaped.lines {
        let text_offset_x = text_offset_x(line);
        let baseline = layout.y() + line.y;
        let rect_start = geo.rects.len();
        let over_start = geo.over_text_rects.len();
        append_decorations(geo, style, layout, line, &shaped.ranges, text_offset_x, opacity, color);
        geo.rect_baselines
            .extend((rect_start..geo.rects.len()).map(|index| (index, baseline)));
        geo.over_text_rect_baselines
            .extend((over_start..geo.over_text_rects.len()).map(|index| (index, baseline)));
        let origin = LineOrigin {
            x: layout.x() + text_offset_x,
            y: layout.y(),
            baseline,
            sampler: text_sampler,
        };
        let ink = Ink {
            color,
            ranges: &shaped.ranges,
        };
        push_line_glyphs(geo, style, line, origin, opacity, ink, selected);
    }
    if let Some(shadow) = blurred
        && all_opaque
        && first_glyph < geo.text.len()
    {
        let op = FilterOp::DropShadow(shadow);
        geo.text_effects.push(TextEffect {
            glyphs: first_glyph..geo.text.len(),
            reach: op.reach(),
            effects: vec![super::cache::paint_filter_op(&op, color)],
            shadow_only: false,
        });
    }
}

fn all_foreground_glyphs_opaque(
    lines: &[acacia_text::ShapedLine],
    style: &ComputedStyle,
    opacity: f32,
    color: Color,
    ranges: &[RangeClass],
    selected: Option<&SelectedRun>,
) -> bool {
    if opacity < 1.0 - f32::EPSILON {
        return false;
    }
    let ink = Ink { color, ranges };
    for line in lines {
        for glyph in &line.glyphs {
            let fill = match selected {
                Some(run) if glyph.source_start >= run.range.start && glyph.source_end <= run.range.end => run.color,
                _ => style.text_fill_color.resolve(ink.of(glyph)),
            };
            if fill.a() < 1.0 - f32::EPSILON {
                return false;
            }
            if style.text_stroke_width > 0.0 && style.text_stroke_color.resolve(ink.of(glyph)).a() < 1.0 - f32::EPSILON
            {
                return false;
            }
        }
    }
    true
}

/// Emit the rules `text-decoration` asks for on one shaped line.
///
/// The rules come from the shape, which placed them from the fonts its runs
/// shaped in; the style decides which of them are drawn, in what colour, how
/// thick, and in which of the drawn styles. A run of a range whose class
/// declares lines of its own draws those over the element's.
#[allow(clippy::too_many_arguments)]
fn append_decorations(
    geo: &mut NodeGeometry,
    style: &ComputedStyle,
    layout: &acacia_core::Rect,
    line: &acacia_text::ShapedLine,
    ranges: &[RangeClass],
    text_offset_x: f32,
    opacity: f32,
    color: Color,
) {
    let own = Rules {
        lines: style.text_decoration_line,
        style: style.text_decoration_style,
        thickness: style.text_decoration_thickness,
        color: srgb_rgba(style.text_decoration_color.resolve(color), opacity),
    };
    for run in &line.decorations {
        let x = layout.x() + text_offset_x + run.x;
        if !own.lines.is_none() {
            own.push(geo, run, x, layout.y());
        }
        if let Some(rules) = range_class(ranges, run.metadata).and_then(|class| Rules::of_range(class, color, opacity))
        {
            rules.push(geo, run, x, layout.y());
        }
    }
}

pub(super) fn shaped_line_width(line: &acacia_text::ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0f32, f32::max)
}

pub(crate) fn line_text_offset_x(text_align: TextAlign, layout_width: f32, line_width: f32) -> f32 {
    let remaining = (layout_width - line_width).max(0.0);
    match text_align {
        TextAlign::Center => remaining * 0.5,
        TextAlign::Right => remaining,
        TextAlign::Left | TextAlign::Justify => 0.0,
    }
}

/// Push the instances of a node's outline, which is drawn outside the box and
/// so is replayed before the box's own overflow clip is pushed: what clipped
/// the box clips its outline, and the box's own clip does not.
pub(super) fn replay_outline_with_opacity(geo: &NodeGeometry, builder: &mut DrawListBuilder, opacity: f32) {
    let apply = (opacity - 1.0).abs() > f32::EPSILON;
    for r in &geo.outline_rects {
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_rect(r);
    }
}

/// Push all instances from a [`NodeGeometry`] into the draw-list builder,
/// multiplying every instance's alpha channel by `opacity`. When `opacity`
/// is 1.0 the multiplication is skipped, avoiding needless copies.
pub(super) fn replay_geometry_with_opacity(geo: &NodeGeometry, builder: &mut DrawListBuilder, opacity: f32) {
    replay_geometry_with_style(geo, None, builder, opacity);
}

/// Replay [`NodeGeometry`] with optional node style/layout context so cached
/// surfaces preserve `border-radius`, `background-clip`, and `content-box`
/// framing under their node transform.
pub(super) fn replay_geometry_with_style(
    geo: &NodeGeometry,
    style_box: Option<(&ComputedStyle, &acacia_core::Rect, acacia_ui_style::Transform)>,
    builder: &mut DrawListBuilder,
    opacity: f32,
) {
    replay_box_surfaces_with_style(geo, style_box, builder, opacity);
    replay_box_text_with_opacity(geo, builder, opacity);
}

fn with_optional_clip(
    builder: &mut DrawListBuilder,
    clip: Option<acacia_ui_paint::ClipShape>,
    f: impl FnOnce(&mut DrawListBuilder),
) {
    if let Some(shape) = clip {
        builder.push_clip_shape(shape);
        f(builder);
        builder.pop_clip();
    } else {
        f(builder);
    }
}

fn rounded_clip_for(
    rect: &acacia_core::Rect,
    radii: [[f32; 2]; 4],
    transform: acacia_ui_style::Transform,
) -> acacia_ui_paint::ClipShape {
    transform_clip_shape(
        acacia_ui_paint::ClipShape::rounded_rect([rect.x(), rect.y(), rect.width(), rect.height()], radii),
        transform,
    )
}

fn approx_box(pos: [f32; 2], size: [f32; 2], rect: &acacia_core::Rect) -> bool {
    (pos[0] - rect.x()).abs() < 0.01
        && (pos[1] - rect.y()).abs() < 0.01
        && (size[0] - rect.width()).abs() < 0.01
        && (size[1] - rect.height()).abs() < 0.01
}

fn replay_background_gradient(
    g: &acacia_ui_paint::UIGradientQuad,
    clip_box: Option<(&PaintedBox, acacia_ui_style::Transform)>,
    opacity: f32,
    apply: bool,
    builder: &mut DrawListBuilder,
) {
    let mut g = g.clone();
    if apply {
        g.color[3] *= opacity;
    }
    let clip = clip_box.and_then(|(bg_clip, transform)| {
        let needs_clip = bg_clip.has_elliptical_radii() || !approx_box(g.position, g.size, &bg_clip.rect);
        needs_clip.then(|| rounded_clip_for(&bg_clip.rect, bg_clip.elliptical_radii, transform))
    });
    with_optional_clip(builder, clip, |builder| builder.push_gradient(g));
}

fn replay_background_image(
    i: &UIImageInstance,
    clip_box: Option<(&PaintedBox, acacia_ui_style::Transform)>,
    opacity: f32,
    apply: bool,
    builder: &mut DrawListBuilder,
) {
    let mut i = i.clone();
    if apply {
        i.instance.color[3] *= opacity;
    }
    if let Some((bg_clip, transform)) = clip_box {
        if approx_box(i.instance.position, i.instance.size, &bg_clip.rect) {
            builder.push_image_with_radii(i, bg_clip.elliptical_radii);
        } else {
            let clip = rounded_clip_for(&bg_clip.rect, bg_clip.elliptical_radii, transform);
            with_optional_clip(builder, Some(clip), |builder| {
                builder.push_image_with_radii(i, [[0.0; 2]; 4]);
            });
        }
    } else {
        builder.push_image_with_radii(i, [[0.0; 2]; 4]);
    }
}

/// Replay a node's box-level painted primitives in CSS paint order:
/// outset shadows -> background fill/gradients/images -> inset shadows ->
/// borders & nine-slices -> replaced/vector content -> line baselines &
/// native control chrome.
pub(super) fn replay_box_surfaces_with_style(
    geo: &NodeGeometry,
    style_box: Option<(&ComputedStyle, &acacia_core::Rect, acacia_ui_style::Transform)>,
    builder: &mut DrawListBuilder,
    opacity: f32,
) {
    let apply = (opacity - 1.0).abs() > f32::EPSILON;
    let cb_width = style_box.map_or(0.0, |(_, layout, _)| {
        if geo.cb_width > 0.0 {
            geo.cb_width
        } else {
            layout.width()
        }
    });
    let shadow_extras =
        style_box.map(|(style, layout, _)| shadow_extras_for_replay(style, layout, cb_width, &geo.shadows));
    let style_boxes = style_box.map(|(style, layout, transform)| {
        let outer_radii = constrained_elliptical_corner_radii(style, layout.width(), layout.height());
        let bg_clip = background_paint_box(style, layout, cb_width);
        let pad_box = padding_paint_box(style, layout, cb_width);
        let content_box = content_paint_box(style, layout, cb_width);
        (style, layout, transform, outer_radii, bg_clip, pad_box, content_box)
    });

    // 1. Outset box-shadows (behind background).
    for (index, s) in geo.shadows.iter().enumerate() {
        if s.inset > 0.5 {
            continue;
        }
        let mut s = *s;
        if apply {
            s.color[3] *= opacity;
        }
        let extra = shadow_extras
            .as_ref()
            .and_then(|extras| extras.get(index).copied().flatten());
        builder.push_shadow_with_extra(s, extra);
    }

    // 2. Background colour fills.
    let bg_fill_clip = style_boxes.as_ref().and_then(|(_, _, transform, _, bg_clip, _, _)| {
        bg_clip
            .has_elliptical_radii()
            .then(|| rounded_clip_for(&bg_clip.rect, bg_clip.elliptical_radii, *transform))
    });
    let has_bg_fills = geo
        .rects
        .iter()
        .enumerate()
        .any(|(i, r)| r.border_widths == [0.0; 4] && !geo.rect_baselines.contains_key(&i));
    if has_bg_fills {
        with_optional_clip(builder, bg_fill_clip, |builder| {
            for (index, r) in geo.rects.iter().enumerate() {
                if r.border_widths != [0.0; 4] || geo.rect_baselines.contains_key(&index) {
                    continue;
                }
                let mut r = *r;
                if apply {
                    r.color[3] *= opacity;
                }
                builder.push_rect(r);
            }
        });
    }

    // 3. Background gradients & background images (multi-layer back-to-front, plus legacy buckets).
    for layer in &geo.background_layers {
        let clip_box = style_boxes.as_ref().map(|(style, layout, transform, _, _, _, _)| {
            let b = paint_box(style, layer.clip, layout, cb_width);
            (b, *transform)
        });
        match &layer.kind {
            BackgroundLayerKind::Gradient(g) => {
                replay_background_gradient(g, clip_box.as_ref().map(|(b, t)| (b, *t)), opacity, apply, builder);
            }
            BackgroundLayerKind::Image(i) => {
                replay_background_image(i, clip_box.as_ref().map(|(b, t)| (b, *t)), opacity, apply, builder);
            }
        }
    }
    for g in &geo.gradients {
        let clip_box = style_boxes
            .as_ref()
            .map(|(_, _, transform, _, bg_clip, _, _)| (bg_clip, *transform));
        replay_background_gradient(g, clip_box, opacity, apply, builder);
    }
    for i in &geo.images {
        if !matches!(i.placement, UIImagePlacement::Background(_)) {
            continue;
        }
        let clip_box = style_boxes
            .as_ref()
            .map(|(_, _, transform, _, bg_clip, _, _)| (bg_clip, *transform));
        replay_background_image(i, clip_box, opacity, apply, builder);
    }

    // 4. Inset box-shadows (after background fills/gradients/images, before borders & content).
    let has_inset_shadows = geo.shadows.iter().any(|s| s.inset > 0.5);
    if has_inset_shadows {
        let inset_clip = style_boxes.as_ref().and_then(|(_, _, transform, _, _, pad_box, _)| {
            pad_box
                .has_elliptical_radii()
                .then(|| rounded_clip_for(&pad_box.rect, pad_box.elliptical_radii, *transform))
        });
        with_optional_clip(builder, inset_clip, |builder| {
            for (index, s) in geo.shadows.iter().enumerate() {
                if s.inset <= 0.5 {
                    continue;
                }
                let mut s = *s;
                if apply {
                    s.color[3] *= opacity;
                }
                let extra = shadow_extras
                    .as_ref()
                    .and_then(|extras| extras.get(index).copied().flatten());
                builder.push_shadow_with_extra(s, extra);
            }
        });
    }

    // 5. Borders.
    let has_borders = geo.rects.iter().any(|r| r.border_widths != [0.0; 4]);
    if has_borders {
        let border_clip = style_boxes
            .as_ref()
            .and_then(|(_, layout, transform, outer_radii, _, _, _)| {
                has_elliptical_radii(*outer_radii).then(|| rounded_clip_for(layout, *outer_radii, *transform))
            });
        with_optional_clip(builder, border_clip, |builder| {
            for (index, r) in geo.rects.iter().enumerate() {
                if r.border_widths == [0.0; 4] {
                    continue;
                }
                let mut r = *r;
                if apply {
                    r.color[3] *= opacity;
                }
                let border = geo.rect_borders.get(&index).copied().map(|mut border| {
                    if apply {
                        for color in &mut border.colors {
                            color[3] *= opacity;
                        }
                    }
                    border
                });
                builder.push_rect_with_border(r, border);
            }
        });
    }

    // 6. Nine-slice border images.
    for ns in &geo.nine_slices {
        if apply {
            let mut quads = ns.quads;
            for q in &mut quads {
                q.color[3] *= opacity;
            }
            builder.push_nine_slice(&ns.key, ns.source, ns.sampler, &quads);
        } else {
            builder.push_nine_slice(&ns.key, ns.source, ns.sampler, &ns.quads);
        }
    }

    // 7. Replaced vector SVGs & vector paths.
    if !geo.path_vertices.is_empty() {
        let vector_clip = style_boxes
            .as_ref()
            .and_then(|(_, _, transform, _, _, _, content_box)| {
                (geo.replaced_vector && has_nonzero_radii(content_box.elliptical_radii))
                    .then(|| rounded_clip_for(&content_box.rect, content_box.elliptical_radii, *transform))
            });
        with_optional_clip(builder, vector_clip, |builder| {
            for vertex in &geo.path_vertices {
                let mut vertex = *vertex;
                vertex.color[3] *= opacity;
                builder.push_path_vertex(vertex);
            }
        });
    }

    // 8. Replaced `<img>` / `<video>` images (framed inside content-box).
    for i in &geo.images {
        if matches!(i.placement, UIImagePlacement::Background(_)) {
            continue;
        }
        let mut i = i.clone();
        if apply {
            i.instance.color[3] *= opacity;
        }
        let radii = if let Some((style, _, _, _, _, _, ref content_box)) = style_boxes {
            if approx_box(i.instance.position, i.instance.size, &content_box.rect) {
                content_box.elliptical_radii
            } else {
                constrained_elliptical_corner_radii(style, i.instance.size[0], i.instance.size[1])
            }
        } else {
            [[0.0; 2]; 4]
        };
        builder.push_image_with_radii(i, radii);
    }

    // 9. Inline text underlines/overlines (under glyphs) & native controls.
    for (index, r) in geo.rects.iter().enumerate() {
        if r.border_widths != [0.0; 4] || !geo.rect_baselines.contains_key(&index) {
            continue;
        }
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_line_rect(r, geo.rect_baselines.get(&index).copied());
    }
    for (index, r) in geo.control_rects.iter().enumerate() {
        let mut r = *r;
        r.color = acacia_ui_paint::linear_to_srgb(r.color);
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_line_rect(r, geo.control_rect_baselines.get(&index).copied());
    }
    if !geo.control_parts.is_empty() {
        let transform = style_box.map_or(acacia_ui_style::Transform::IDENTITY, |(_, _, transform)| transform);
        for part in &geo.control_parts {
            replay_box_surfaces_with_style(
                &part.geometry,
                Some((&part.style, &part.layout, transform)),
                builder,
                opacity,
            );
            replay_outline_with_opacity(&part.geometry, builder, opacity);
        }
    }
}

/// Replay a node's direct text glyphs, text shadows, and text highlights/carets.
pub(super) fn replay_box_text_with_opacity(geo: &NodeGeometry, builder: &mut DrawListBuilder, opacity: f32) {
    let apply = (opacity - 1.0).abs() > f32::EPSILON;
    // The casting glyphs go in a layer of their own, grown to where they are
    // drawn: its reach is what the shadow adds around them.
    let mut active_effect = None;
    for (index, t) in geo.text.iter().enumerate() {
        if active_effect.is_none()
            && let Some(cast) = geo
                .text_effects
                .iter()
                .find(|cast| !cast.glyphs.is_empty() && cast.glyphs.start == index)
        {
            builder.push_layer(cast.reach, cast.effects_for_opacity(opacity, apply));
            builder.grow_layers_by_instances(text_bounds(&geo.text[cast.glyphs.clone()]));
            active_effect = Some(cast);
        }
        let mut t = *t;
        if apply && !active_effect.is_some_and(|cast| cast.shadow_only) {
            t.color[3] *= opacity;
        }
        builder.push_line_text_with_sdf(
            t,
            geo.text_baselines.get(&index).copied(),
            geo.text_sdf_ranges.get(&index).copied().unwrap_or(0.0),
            geo.text_samplers.get(&index).copied().unwrap_or_default(),
        );
        if active_effect.is_some_and(|cast| cast.glyphs.end == index + 1) {
            builder.pop_layer();
            active_effect = None;
        }
    }
    for (index, r) in geo.over_text_rects.iter().enumerate() {
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_line_rect(r, geo.over_text_rect_baselines.get(&index).copied());
    }
}

/// The rectangle `text` covers, in the space it was tessellated in.
fn text_bounds(text: &[UITextInstance]) -> [f32; 4] {
    let [x0, y0, x1, y1] = text.iter().fold(
        [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY],
        |[x0, y0, x1, y1], quad| {
            let [x, y] = quad.position;
            let [w, h] = quad.size;
            [x0.min(x), y0.min(y), x1.max(x + w), y1.max(y + h)]
        },
    );
    [x0, y0, x1 - x0, y1 - y0]
}
