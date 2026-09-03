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
    Dynamic(UiDynamicSourceId),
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
    layout: &acacia_ui_layout::LayoutResult,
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

    // Outset box shadows (rendered behind the element)
    for shadow in &style.box_shadow {
        if shadow.inset {
            continue;
        }
        let sc = shadow.color;
        let expand = shadow.spread_radius + shadow.blur_radius;
        let sx = layout.x + shadow.offset_x - expand;
        let sy = layout.y + shadow.offset_y - expand;
        let sw = layout.width + 2.0 * expand;
        let sh = layout.height + 2.0 * expand;
        geo.shadows.push(UiShadowInstance {
            position: [sx, sy],
            size: [sw, sh],
            color: [sc.r, sc.g, sc.b, sc.a * opacity],
            corner_radius: shadow_corner_radius,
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
            [bg.r, bg.g, bg.b, bg.a * opacity],
            background.corner_radii,
        ));
    }

    // Background image: a backdrop behind the element's own content, sized and
    // tiled by the background longhands inside the same clipped box, which is
    // what makes `background-size: cover` cover the clip rather than the border
    // box it no longer reaches.
    let sampler = ui_image_sampler(style.image_rendering);
    if background_paints && !style.background_image.is_empty() {
        geo.images.push(UiImageInstance {
            source: UiImageSource::Asset(style.background_image.clone()),
            instance: image_quad(&background.rect, opacity),
            placement: UiImagePlacement::Background(ui_background_image_layout(style)),
            sampler,
        });
    }

    let paints = layout.width > 0.0 && layout.height > 0.0;

    // The element's own pixels, over that backdrop. A package's attached
    // surface and an `<img>`'s catalog image are the same kind of content and
    // are fitted the same way, so a video and a photograph letterbox alike
    // rather than one stretching because it arrived down a different path.
    let replaced_source = match replaced {
        ReplacedImage::Dynamic(id) => Some(UiImageSource::Dynamic(id)),
        ReplacedImage::Asset(key) if !key.is_empty() => Some(UiImageSource::Asset(key.to_owned())),
        ReplacedImage::Asset(_) | ReplacedImage::None => None,
    };
    if let (true, Some(source)) = (paints, replaced_source) {
        geo.images.push(UiImageInstance {
            source,
            instance: image_quad(layout, opacity),
            placement: UiImagePlacement::Object(ui_object_image_layout(style)),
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

    // Inset box shadows (rendered inside the element, after background/borders)
    for shadow in &style.box_shadow {
        if !shadow.inset {
            continue;
        }
        let sc = shadow.color;
        let sx = layout.x + shadow.offset_x;
        let sy = layout.y + shadow.offset_y;
        let sw = layout.width;
        let sh = layout.height;
        geo.shadows.push(UiShadowInstance {
            position: [sx, sy],
            size: [sw, sh],
            color: [sc.r, sc.g, sc.b, sc.a * opacity],
            corner_radius: shadow_corner_radius,
            blur_radius: shadow.blur_radius,
            inset: 1.0,
            _padding: 0.0,
        });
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

#[allow(clippy::too_many_arguments)]
pub(super) fn append_shaped_text(
    geo: &mut NodeGeometry,
    style: &ComputedStyle,
    layout: &acacia_ui_layout::LayoutResult,
    shaped: &ShapedText,
    opacity: f32,
    positioning: TextPositioning,
    color: Color,
    selected: Option<&SelectedRun>,
) {
    for line in &shaped.lines {
        let text_offset_x = match positioning {
            TextPositioning::Flow => {
                line_text_offset_x(style.text_align, layout.width, shaped_line_width(line))
            }
            TextPositioning::Positioned => 0.0,
        };
        append_decorations(geo, style, layout, line, text_offset_x, opacity, color);
        for glyph in &line.glyphs {
            // A glyph is drawn in the selection's colour only while the whole
            // cluster it came from is selected: a cluster the selection ends
            // inside is one glyph and cannot be two colours.
            let color = match selected {
                Some(run)
                    if glyph.source_start >= run.range.start
                        && glyph.source_end <= run.range.end =>
                {
                    run.color
                }
                _ => color,
            };
            if glyph.width > 0.0 && glyph.height > 0.0 {
                // The pen position is logical and the atlas bearing has already
                // been converted back to logical pixels, so the quad stays the
                // same size whatever scale it was rasterized at.
                geo.text.push(UiTextInstance {
                    position: [
                        layout.x + text_offset_x + glyph.x + glyph.raster_offset[0],
                        layout.y + glyph.y + glyph.raster_offset[1],
                    ],
                    size: [glyph.width, glyph.height],
                    uv_min: glyph.uv_min,
                    uv_max: glyph.uv_max,
                    color: [color.r, color.g, color.b, color.a * opacity],
                });
            }
        }
    }
}

/// Emit the rules `text-decoration` asks for on one shaped line.
///
/// The rules come from the shape, which placed them from the fonts its runs
/// shaped in; the style decides which of them are drawn, in what colour, how
/// thick, and in which of the drawn styles. Underline and overline go in with
/// the other rects, behind the glyphs; line-through goes over them, which is
/// the painting order CSS Text Decoration states.
#[allow(clippy::too_many_arguments)]
fn append_decorations(
    geo: &mut NodeGeometry,
    style: &ComputedStyle,
    layout: &acacia_ui_layout::LayoutResult,
    line: &acacia_ui_text::ShapedLine,
    text_offset_x: f32,
    opacity: f32,
    color: Color,
) {
    let lines = style.text_decoration_line;
    if lines.is_none() {
        return;
    }
    let color = style.text_decoration_color.resolve(color);
    let color = [color.r, color.g, color.b, color.a * opacity];
    let thickness = style.text_decoration_thickness;
    let drawn = style.text_decoration_style;
    for run in &line.decorations {
        let x = layout.x + text_offset_x + run.x;
        let mut rule = |top: f32, from_font: f32, over_text: bool| {
            let height = thickness.resolve(from_font);
            let bucket = if over_text {
                &mut geo.over_text_rects
            } else {
                &mut geo.rects
            };
            decoration::push_rule(bucket, drawn, x, layout.y + top, run.width, height, color);
        };
        if lines.underline {
            rule(run.underline_top, run.underline_thickness, false);
        }
        if lines.overline {
            rule(run.overline_top, run.underline_thickness, false);
        }
        if lines.line_through {
            rule(run.line_through_top, run.line_through_thickness, true);
        }
    }
}

fn ui_image_length(value: LengthPercentage) -> UiImageLength {
    match value {
        LengthPercentage::Px(value) => UiImageLength::Px(value),
        LengthPercentage::Percent(value) => UiImageLength::Percent(value),
    }
}

fn ui_background_size_value(value: BackgroundSizeValue) -> UiBackgroundSizeValue {
    match value {
        BackgroundSizeValue::Auto => UiBackgroundSizeValue::Auto,
        BackgroundSizeValue::Length(value) => UiBackgroundSizeValue::Length(ui_image_length(value)),
    }
}

fn ui_background_position_axis(value: BackgroundPositionAxis) -> UiBackgroundPositionAxis {
    match value {
        BackgroundPositionAxis::Offset(value) => {
            UiBackgroundPositionAxis::Offset(ui_image_length(value))
        }
        BackgroundPositionAxis::Start(value) => {
            UiBackgroundPositionAxis::Start(ui_image_length(value))
        }
        BackgroundPositionAxis::End(value) => UiBackgroundPositionAxis::End(ui_image_length(value)),
    }
}

fn ui_background_repeat_style(value: BackgroundRepeatStyle) -> UiBackgroundRepeatStyle {
    match value {
        BackgroundRepeatStyle::Repeat => UiBackgroundRepeatStyle::Repeat,
        BackgroundRepeatStyle::NoRepeat => UiBackgroundRepeatStyle::NoRepeat,
        BackgroundRepeatStyle::Space => UiBackgroundRepeatStyle::Space,
        BackgroundRepeatStyle::Round => UiBackgroundRepeatStyle::Round,
    }
}

fn ui_background_image_layout(style: &ComputedStyle) -> UiBackgroundImageLayout {
    let size = match style.background_size {
        BackgroundSize::Explicit { width, height } => UiBackgroundSize::Explicit {
            width: ui_background_size_value(width),
            height: ui_background_size_value(height),
        },
        BackgroundSize::Cover => UiBackgroundSize::Cover,
        BackgroundSize::Contain => UiBackgroundSize::Contain,
    };
    UiBackgroundImageLayout {
        size,
        position: [
            ui_background_position_axis(style.background_position.x),
            ui_background_position_axis(style.background_position.y),
        ],
        repeat: [
            ui_background_repeat_style(style.background_repeat.x),
            ui_background_repeat_style(style.background_repeat.y),
        ],
    }
}

fn ui_object_fit(value: ObjectFit) -> UiObjectFit {
    match value {
        ObjectFit::Fill => UiObjectFit::Fill,
        ObjectFit::Contain => UiObjectFit::Contain,
        ObjectFit::Cover => UiObjectFit::Cover,
        ObjectFit::None => UiObjectFit::None,
        ObjectFit::ScaleDown => UiObjectFit::ScaleDown,
    }
}

fn ui_object_image_layout(style: &ComputedStyle) -> UiObjectImageLayout {
    UiObjectImageLayout {
        fit: ui_object_fit(style.object_fit),
        position: [
            ui_background_position_axis(style.object_position.x),
            ui_background_position_axis(style.object_position.y),
        ],
    }
}

/// The quad an image fills: the element's box, whole and unflipped. What the
/// image does inside it is the placement's business, not the quad's.
/// The sampler policy an element's images are filtered with.
pub(super) fn ui_image_sampler(value: ImageRendering) -> UiImageSampler {
    match value {
        ImageRendering::Smooth => UiImageSampler::Smooth,
        ImageRendering::Pixelated => UiImageSampler::Pixelated,
    }
}

fn image_quad(layout: &acacia_ui_layout::LayoutResult, opacity: f32) -> UiTextInstance {
    UiTextInstance {
        position: [layout.x, layout.y],
        size: [layout.width, layout.height],
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        color: [1.0, 1.0, 1.0, opacity],
    }
}

pub(super) fn shaped_line_width(line: &acacia_ui_text::ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0f32, f32::max)
}

pub(in crate::systems) fn line_text_offset_x(
    text_align: TextAlign,
    layout_width: f32,
    line_width: f32,
) -> f32 {
    let remaining = (layout_width - line_width).max(0.0);
    match text_align {
        TextAlign::Center => remaining * 0.5,
        TextAlign::Right => remaining,
        TextAlign::Left | TextAlign::Justify => 0.0,
    }
}

/// Push all instances from a [`NodeGeometry`] into the draw-list builder.
pub(super) fn replay_geometry(geo: &NodeGeometry, builder: &mut DrawListBuilder) {
    replay_geometry_with_opacity(geo, builder, 1.0);
}

/// Push all instances from a [`NodeGeometry`] into the draw-list builder,
/// multiplying every instance's alpha channel by `opacity`. When `opacity`
/// is 1.0 the multiplication is skipped, avoiding needless copies.
pub(super) fn replay_geometry_with_opacity(
    geo: &NodeGeometry,
    builder: &mut DrawListBuilder,
    opacity: f32,
) {
    let apply = (opacity - 1.0).abs() > f32::EPSILON;
    for s in &geo.shadows {
        let mut s = *s;
        if apply {
            s.color[3] *= opacity;
        }
        builder.push_shadow(s);
    }
    for r in &geo.rects {
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_rect(r);
    }
    for i in &geo.images {
        let mut i = i.clone();
        if apply {
            i.instance.color[3] *= opacity;
        }
        builder.push_image(i);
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
    for r in &geo.control_rects {
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_rect(r);
    }
    for t in &geo.text {
        let mut t = *t;
        if apply {
            t.color[3] *= opacity;
        }
        builder.push_text(t);
    }
    for r in &geo.over_text_rects {
        let mut r = *r;
        if apply {
            r.color[3] *= opacity;
        }
        builder.push_rect(r);
    }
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
    let tl = resolve_lp(&style.border_radius.top_left, w).max(0.0);
    let tr = resolve_lp(&style.border_radius.top_right, w).max(0.0);
    let br = resolve_lp(&style.border_radius.bottom_right, w).max(0.0);
    let bl = resolve_lp(&style.border_radius.bottom_left, w).max(0.0);

    let ratio = |sum: f32, len: f32| {
        if sum > len && sum > 0.0 {
            len / sum
        } else {
            1.0
        }
    };
    let f = 1.0f32
        .min(ratio(tl + tr, w)) // top edge
        .min(ratio(bl + br, w)) // bottom edge
        .min(ratio(tl + bl, h)) // left edge
        .min(ratio(tr + br, h)); // right edge

    [tl * f, tr * f, br * f, bl * f]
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
    let side_color = |c: acacia_ui_style::Color| [c.r, c.g, c.b, c.a * opacity];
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
            rects.push(UiRectInstance::solid(
                [x + w - right, y + top],
                [right, inner_h],
                cr,
            ));
        }
    }
}
