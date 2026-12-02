use acacia_ui_style::{FilterOp, RangeClass, TextShadow};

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
    Package(&'a UiImageSource, Option<UiImagePlacement>),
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
    shaped: Option<&ShapedText>,
    opacity: f32,
    text_positioning: TextPositioning,
    text_color: Option<Color>,
    replaced: ReplacedImage<'_>,
    selected: Option<&SelectedRun>,
) -> NodeGeometry {
    let mut geo = NodeGeometry::default();
    // Per-corner radii (px), resolved and constrained by the CSS border-radius
    // overlap rule against the border box. Shared by the background fill and the
    // border stroke so both follow the same rounded contour.
    let corner_radii = constrained_corner_radii(style, layout.width, layout.height);
    // Box shadows keep a single uniform corner radius (the top-left corner),
    // matching the pre-per-corner behaviour.
    let shadow_corner_radius = corner_radii[0];

    // CSS lists the frontmost shadow first; draw back-to-front.
    for shadow in style.box_shadow.iter().rev() {
        if shadow.inset {
            continue;
        }
        let sc = shadow.color;
        let shape_width = layout.width + 2.0 * shadow.spread_radius;
        let shape_height = layout.height + 2.0 * shadow.spread_radius;
        if shape_width <= 0.0 || shape_height <= 0.0 {
            continue;
        }
        // Gaussian blur falls off cleanly by 3 * sigma = 1.5 * blur_radius.
        let expand = shadow.spread_radius + 1.5 * shadow.blur_radius.max(0.0);
        let sx = layout.x + shadow.offset_x - expand;
        let sy = layout.y + shadow.offset_y - expand;
        let sw = layout.width + 2.0 * expand;
        let sh = layout.height + 2.0 * expand;
        geo.shadows.push(UiShadowInstance {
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

    // Background. `background-clip` names the box the colour and the image are
    // both painted inside, so both are emitted at that box rather than at the
    // border box; the reduced radii keep a clipped background flush against the
    // inside of the border painted over it.
    let background = background_paint_box(style, layout, corner_radii);
    let background_paints = background.rect.width > 0.0 && background.rect.height > 0.0;
    let bg = style.background_color;
    if bg.a > 0.0 && background_paints {
        geo.rects.push(UiRectInstance::fill(
            [background.rect.x, background.rect.y],
            [background.rect.width, background.rect.height],
            srgb_rgba(bg, opacity),
            background.corner_radii,
        ));
    }

    // Background image: a backdrop behind the element's own content, sized and
    // tiled by the background longhands inside the same clipped box, which is
    // what makes `background-size: cover` cover the clip rather than the border
    // box it no longer reaches.
    let sampler = ui_image_sampler(style.image_rendering);
    if background_paints {
        emit_background_image(&mut geo, style, &background, opacity, sampler);
    }

    let paints = layout.width > 0.0 && layout.height > 0.0;

    // The element's own pixels, over that backdrop. A package's attached
    // surface and an `<img>`'s catalog image are the same kind of content and
    // are fitted the same way, so a video and a photograph letterbox alike
    // rather than one stretching because it arrived down a different path.
    let replaced_source = match replaced {
        ReplacedImage::Package(source, _) => Some(source.clone()),
        ReplacedImage::Asset(key) if !key.is_empty() => Some(UiImageSource::Asset(key.to_owned())),
        ReplacedImage::Asset(_) | ReplacedImage::None => None,
    };
    if let (true, Some(source)) = (paints, replaced_source) {
        geo.images.push(UiImageInstance {
            source,
            instance: image_quad(layout, opacity),
            placement: match replaced {
                ReplacedImage::Package(_, Some(placement)) => placement,
                _ => UiImagePlacement::Object(ui_object_image_layout(style)),
            },
            sampler,
        });
    }

    // Borders
    emit_borders_to_geo(
        style,
        layout.x,
        layout.y,
        layout.width,
        layout.height,
        opacity,
        corner_radii,
        &mut geo.rects,
    );

    // Border image (nine-slice). Painted over the background and border, matching
    // CSS where a border image supplants the border-style border. The source UV
    // sub-rects are finalized at GPU upload from the descriptor + resolved atlas
    // rect, so the cached destination geometry stays load-independent.
    if !style.border_image.source.is_empty() && layout.width > 0.0 && layout.height > 0.0 {
        let ns = build_nine_slice(
            &style.border_image,
            style,
            layout.x,
            layout.y,
            layout.width,
            layout.height,
            opacity,
        );
        geo.nine_slices.push(ns);
    }

    // The outline, which is the one thing a box paints outside itself, so it
    // travels in its own bucket and is replayed before the box's own overflow
    // clip is pushed.
    push_outline(style, layout, opacity, corner_radii, &mut geo.outline_rects);

    // Inset box shadows (rendered inside the element's padding-box, after background/borders)
    let (pad_rect, pad_radii) =
        inset_padding_box(style, [layout.x, layout.y, layout.width, layout.height], corner_radii);
    if pad_rect[2] > 0.0 && pad_rect[3] > 0.0 {
        for shadow in style.box_shadow.iter().rev() {
            if !shadow.inset {
                continue;
            }
            geo.shadows.push(UiShadowInstance {
                position: [pad_rect[0], pad_rect[1]],
                size: [pad_rect[2], pad_rect[3]],
                color: srgb_rgba(shadow.color, opacity),
                corner_radius: pad_radii[0],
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

fn inset_padding_box(style: &ComputedStyle, border_box: [f32; 4], corner_radii: [f32; 4]) -> ([f32; 4], [f32; 4]) {
    let bw = sides_px(&style.border_width, border_box[2], border_box[3]);
    let pad_rect = [
        border_box[0] + bw[3],
        border_box[1] + bw[0],
        (border_box[2] - bw[1] - bw[3]).max(0.0),
        (border_box[3] - bw[0] - bw[2]).max(0.0),
    ];
    let pad_radii = [
        (corner_radii[0] - bw[0].max(bw[3])).max(0.0),
        (corner_radii[1] - bw[0].max(bw[1])).max(0.0),
        (corner_radii[2] - bw[2].max(bw[1])).max(0.0),
        (corner_radii[3] - bw[2].max(bw[3])).max(0.0),
    ];
    (pad_rect, pad_radii)
}

fn shadow_extra_for_box(
    style: &ComputedStyle,
    border_box: [f32; 4],
    shadow: &acacia_ui_style::BoxShadow,
) -> acacia_ui_paint::UiShadowExtra {
    let border_radii = constrained_corner_radii(style, border_box[2], border_box[3]);
    if !shadow.inset {
        let shape_w = (border_box[2] + 2.0 * shadow.spread_radius).max(0.0);
        let shape_h = (border_box[3] + 2.0 * shadow.spread_radius).max(0.0);
        let shadow_radii = border_radii.map(|r| {
            spread_shadow_radius(r, shadow.spread_radius)
                .min(0.5 * shape_w)
                .min(0.5 * shape_h)
        });
        acacia_ui_paint::UiShadowExtra {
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
        let (pad_rect, pad_radii) = inset_padding_box(style, border_box, border_radii);
        shadow_extra_for_inset_pad(pad_rect, pad_radii, shadow)
    }
}

fn shadow_extra_for_inset_pad(
    pad_rect: [f32; 4],
    pad_radii: [f32; 4],
    shadow: &acacia_ui_style::BoxShadow,
) -> acacia_ui_paint::UiShadowExtra {
    let open_w = (pad_rect[2] - 2.0 * shadow.spread_radius).max(0.0);
    let open_h = (pad_rect[3] - 2.0 * shadow.spread_radius).max(0.0);
    let shadow_radii = pad_radii.map(|r| {
        spread_shadow_radius(r, -shadow.spread_radius)
            .min(0.5 * open_w)
            .min(0.5 * open_h)
    });
    acacia_ui_paint::UiShadowExtra {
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
    shadows: &[UiShadowInstance],
) -> Vec<Option<acacia_ui_paint::UiShadowExtra>> {
    if shadows.is_empty() || style.box_shadow.is_empty() {
        return vec![None; shadows.len()];
    }
    let border_box = [layout.x, layout.y, layout.width, layout.height];
    let border_radii = constrained_corner_radii(style, border_box[2], border_box[3]);
    let (pad_rect, _) = inset_padding_box(style, border_box, border_radii);

    let active_outset: Vec<&acacia_ui_style::BoxShadow> = style
        .box_shadow
        .iter()
        .rev()
        .filter(|s| {
            !s.inset && layout.width + 2.0 * s.spread_radius > 0.0 && layout.height + 2.0 * s.spread_radius > 0.0
        })
        .collect();
    let active_inset: Vec<&acacia_ui_style::BoxShadow> = if pad_rect[2] > 0.0 && pad_rect[3] > 0.0 {
        style.box_shadow.iter().rev().filter(|s| s.inset).collect()
    } else {
        Vec::new()
    };

    if shadows.len() == active_outset.len() + active_inset.len() {
        return active_outset
            .into_iter()
            .chain(active_inset)
            .map(|spec| Some(shadow_extra_for_box(style, border_box, spec)))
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
                Some(shadow_extra_for_box(style, recovered, spec))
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
    let text_offset_x = |line: &acacia_ui_text::ShapedLine| match positioning {
        TextPositioning::Flow => line_text_offset_x(style.text_align, layout.width, shaped_line_width(line)),
        TextPositioning::Positioned => 0.0,
    };
    // A blurred shadow is the drop shadow of the glyphs, drawn beneath them
    // by the effect a layer of their own is composited through. When any
    // foreground glyph is translucent or transparent, a DropShadow over the
    // foreground layer would fade or erase the shadow; instead, emit opaque
    // shifted shadow casters into their own blurred layer before the glyphs.
    let blurred = style.text_shadow.blurred();
    if blurred.is_none()
        && let TextShadow::Offset { x, y, color, .. } = style.text_shadow
    {
        // Every line's hard shadow goes in before any line's glyphs, so a
        // shadow cast down onto the next line stays behind that line's text.
        let shadow = srgb_rgba(color, opacity);
        for line in &shaped.lines {
            let origin = LineOrigin {
                x: layout.x + text_offset_x(line) + x,
                y: layout.y + y,
                baseline: layout.y + line.y + y,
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
                    x: layout.x + text_offset_x(line) + shadow.offset_x,
                    y: layout.y + shadow.offset_y,
                    baseline: layout.y + line.y + shadow.offset_y,
                };
                push_line_shadow(geo, style, line, origin, caster_color);
            }
            if shadow_first < geo.text.len() {
                let deviation = shadow.deviation();
                let mut effects = vec![UiEffect::Blur(deviation)];
                if shadow_rgba[3] < 1.0 - f32::EPSILON {
                    effects.push(UiEffect::ColorMatrix(UiColorMatrix::opacity(shadow_rgba[3])));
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
        let baseline = layout.y + line.y;
        let rect_start = geo.rects.len();
        let over_start = geo.over_text_rects.len();
        append_decorations(geo, style, layout, line, &shaped.ranges, text_offset_x, opacity, color);
        geo.rect_baselines
            .extend((rect_start..geo.rects.len()).map(|index| (index, baseline)));
        geo.over_text_rect_baselines
            .extend((over_start..geo.over_text_rects.len()).map(|index| (index, baseline)));
        let origin = LineOrigin {
            x: layout.x + text_offset_x,
            y: layout.y,
            baseline,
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
    lines: &[acacia_ui_text::ShapedLine],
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
                _ => ink.of(glyph),
            };
            if fill.a < 1.0 - f32::EPSILON {
                return false;
            }
            if style.text_stroke_width > 0.0 && style.text_stroke_color.resolve(ink.of(glyph)).a < 1.0 - f32::EPSILON {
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
    line: &acacia_ui_text::ShapedLine,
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
        let x = layout.x + text_offset_x + run.x;
        if !own.lines.is_none() {
            own.push(geo, run, x, layout.y);
        }
        if let Some(rules) = range_class(ranges, run.metadata).and_then(|class| Rules::of_range(class, color, opacity))
        {
            rules.push(geo, run, x, layout.y);
        }
    }
}

pub(super) fn shaped_line_width(line: &acacia_ui_text::ShapedLine) -> f32 {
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
/// image quads keep their resolved `border-radius` / `background-clip` radii.
pub(super) fn replay_geometry_with_style(
    geo: &NodeGeometry,
    style_box: Option<(&ComputedStyle, &acacia_core::Rect)>,
    builder: &mut DrawListBuilder,
    opacity: f32,
) {
    replay_box_surfaces_with_style(geo, style_box, builder, opacity);
    replay_box_text_with_opacity(geo, builder, opacity);
}

/// Replay a node's box-level painted primitives (shadows, background, borders,
/// replaced images, nine-slice borders, vector paths, and controls), without
/// its text or outline.
pub(super) fn replay_box_surfaces_with_style(
    geo: &NodeGeometry,
    style_box: Option<(&ComputedStyle, &acacia_core::Rect)>,
    builder: &mut DrawListBuilder,
    opacity: f32,
) {
    let apply = (opacity - 1.0).abs() > f32::EPSILON;
    let shadow_extras = style_box.map(|(style, layout)| shadow_extras_for_replay(style, layout, &geo.shadows));
    for (index, s) in geo.shadows.iter().enumerate() {
        let mut s = *s;
        if apply {
            s.color[3] *= opacity;
        }
        let extra = shadow_extras
            .as_ref()
            .and_then(|extras| extras.get(index).copied().flatten());
        builder.push_shadow_with_extra(s, extra);
    }
    for (index, r) in geo.rects.iter().enumerate() {
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_line_rect(r, geo.rect_baselines.get(&index).copied());
    }
    for vertex in &geo.path_vertices {
        let mut vertex = *vertex;
        vertex.color[3] *= opacity;
        builder.push_path_vertex(vertex);
    }
    for g in &geo.gradients {
        let mut g = g.clone();
        if apply {
            g.color[3] *= opacity;
        }
        builder.push_gradient(g);
    }
    let style_radii = style_box.map(|(style, layout)| {
        let border = constrained_corner_radii(style, layout.width, layout.height);
        let bg = background_paint_box(style, layout, border);
        (style, layout, border, bg)
    });
    for i in &geo.images {
        let mut i = i.clone();
        if apply {
            i.instance.color[3] *= opacity;
        }
        let radii = if let Some((style, layout, border, ref bg)) = style_radii {
            let corner_radii = match i.placement {
                UiImagePlacement::Background(_) => {
                    if (i.instance.size[0] - bg.rect.width).abs() < 0.01
                        && (i.instance.size[1] - bg.rect.height).abs() < 0.01
                    {
                        bg.corner_radii
                    } else {
                        constrained_corner_radii(style, i.instance.size[0], i.instance.size[1])
                    }
                }
                UiImagePlacement::Object(_) | UiImagePlacement::Authored => {
                    if (i.instance.size[0] - layout.width).abs() < 0.01
                        && (i.instance.size[1] - layout.height).abs() < 0.01
                    {
                        border
                    } else {
                        constrained_corner_radii(style, i.instance.size[0], i.instance.size[1])
                    }
                }
            };
            corner_radii.map(|r| [r; 2])
        } else {
            [[0.0; 2]; 4]
        };
        builder.push_image_with_radii(i, radii);
    }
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
    for (index, r) in geo.control_rects.iter().enumerate() {
        let mut r = *r;
        r.color = acacia_ui_paint::linear_to_srgb(r.color);
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_line_rect(r, geo.control_rect_baselines.get(&index).copied());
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
fn text_bounds(text: &[UiTextInstance]) -> [f32; 4] {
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

/// Resolve the four corner radii to pixels and apply the CSS border-radius
/// overlap rule: if two corners sharing an edge have radii summing past that
/// edge's length, every radius is scaled by one factor `f <= 1` so none
/// overflow. Returns `[top_left, top_right, bottom_right, bottom_left]`.
///
/// Percentages resolve against the width (matching the historical single-radius
/// behaviour); the overlap constraint then folds in the height for the vertical
/// edges. The shader additionally clamps each radius to half the box, so the
/// output is always paint-safe.
pub(super) fn constrained_corner_radii(style: &ComputedStyle, w: f32, h: f32) -> [f32; 4] {
    constrain_corner_radii(
        [
            resolve_lp(&style.border_radius.top_left, w),
            resolve_lp(&style.border_radius.top_right, w),
            resolve_lp(&style.border_radius.bottom_right, w),
            resolve_lp(&style.border_radius.bottom_left, w),
        ],
        w,
        h,
    )
}

/// CSS's corner overlap rule: shrink `radii` (`[top_left, top_right,
/// bottom_right, bottom_left]`) by the one factor that stops any pair of
/// corners from claiming more than the edge they share is long.
///
/// The outline runs it again on its own contour, which is the border box's
/// contour grown outwards, so both follow the same rule instead of two
/// spellings of it.
pub(super) fn constrain_corner_radii(radii: [f32; 4], w: f32, h: f32) -> [f32; 4] {
    acacia_ui_paint::clip::constrain_corner_radii(radii.map(|radius| [radius; 2]), w, h).map(|radius| radius[0])
}

/// Emit border geometry into `rects`.
///
/// A rounded border (any non-zero corner radius) with a single colour across
/// all painting sides is emitted as one SDF border ring, so the stroke follows
/// the rounded contour with per-side widths honored. Everything else -- square
/// borders, and rounded borders whose sides differ in colour -- is emitted as
/// up to four per-side edge rects, each carrying its own colour. In the latter
/// mixed case the corners render squared (a documented v1 approximation).
///
/// `border-style` is always treated as solid (dashed/dotted are not parsed and
/// never reach here).
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_borders_to_geo(
    style: &ComputedStyle,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
    corner_radii: [f32; 4],
    rects: &mut Vec<UiRectInstance>,
) {
    let [top, right, bottom, left] = sides_px(&style.border_width, w, h);
    if top <= 0.0 && right <= 0.0 && bottom <= 0.0 && left <= 0.0 {
        return;
    }

    let bc = &style.border_color;
    let side_color = |c: acacia_core::Color| srgb_rgba(c, opacity);
    let ct = side_color(bc.top);
    let cr = side_color(bc.right);
    let cb = side_color(bc.bottom);
    let cl = side_color(bc.left);

    let has_radius = corner_radii.iter().any(|&r| r > 0.0);

    // Determine whether every painting side (visible width and colour) shares a
    // single colour -- the condition under which the single-colour ring can
    // represent the whole border.
    let painting = [
        (top > 0.0 && ct[3] > 0.0, ct),
        (right > 0.0 && cr[3] > 0.0, cr),
        (bottom > 0.0 && cb[3] > 0.0, cb),
        (left > 0.0 && cl[3] > 0.0, cl),
    ];
    let mut uniform_color: Option<[f32; 4]> = None;
    let mut uniform = true;
    for (present, color) in painting.iter() {
        if !present {
            continue;
        }
        match uniform_color {
            None => uniform_color = Some(*color),
            Some(existing) if existing == *color => {}
            Some(_) => {
                uniform = false;
                break;
            }
        }
    }

    if has_radius && uniform {
        if let Some(color) = uniform_color {
            let visible_widths = [
                if ct[3] > 0.0 { top } else { 0.0 },
                if cr[3] > 0.0 { right } else { 0.0 },
                if cb[3] > 0.0 { bottom } else { 0.0 },
                if cl[3] > 0.0 { left } else { 0.0 },
            ];
            rects.push(UiRectInstance::border_ring(
                [x, y],
                [w, h],
                color,
                corner_radii,
                visible_widths,
            ));
        }
        return;
    }

    // Square per-side path: top/bottom span the full width; left/right fill the
    // gap between them, so no corner is double-blended (the historical geometry).
    if top > 0.0 && ct[3] > 0.0 {
        rects.push(UiRectInstance::solid([x, y], [w, top], ct));
    }
    if bottom > 0.0 && cb[3] > 0.0 {
        rects.push(UiRectInstance::solid([x, y + h - bottom], [w, bottom], cb));
    }
    let inner_h = (h - top - bottom).max(0.0);
    if inner_h > 0.0 {
        if left > 0.0 && cl[3] > 0.0 {
            rects.push(UiRectInstance::solid([x, y + top], [left, inner_h], cl));
        }
        if right > 0.0 && cr[3] > 0.0 {
            rects.push(UiRectInstance::solid([x + w - right, y + top], [right, inner_h], cr));
        }
    }
}
