use crate::property::declaration::CssProperty;
use crate::property::{
    BackgroundBox, BackgroundImage, BackgroundPosition, BackgroundPositionAxis, BackgroundRepeat, BackgroundSize,
    BackgroundSizeValue, BorderCollapse, BorderImageSliceValue, BorderImageWidthValue, BorderStyle, BoxShadow,
    CaptionSide, Clear, ClipPath, EmptyCells, FilterList, FilterOp, Float, GradientColorSpace, GradientGeometry,
    HueInterpolation, InterestDelay, LinearDirection, ListStyleType, MaskClip, PositionAlignment, PositionArea,
    PositionSide, PositionTryFallbacks, ScrollSnapAlign, ScrollSnapAlignValue, ScrollSnapAxis, ScrollSnapStop,
    ScrollSnapStrictness, ScrollSnapType, ShapeRadius, Sides, TableLayout, TrackBreadth, TrackComponent, TrackRepeat,
    TrackSize, VerticalAlign, Visibility,
};
use acacia_ui_api::{UIBackgroundRepeatStyle, UIFillRule, UIRadialGradientShape};

use crate::transform::{TransformList, TransformOp};

use super::{fmt_color, fmt_color_or_current, fmt_len, fmt_len_auto, fmt_num, fmt_quoted_string};

pub(super) fn fmt_scroll_and_table_property(property: &CssProperty) -> Option<String> {
    let out = match property {
        CssProperty::ScrollSnapStop(ScrollSnapStop::Normal) => "normal".to_string(),
        CssProperty::ScrollSnapStop(ScrollSnapStop::Always) => "always".to_string(),
        CssProperty::ScrollPaddingTop(value)
        | CssProperty::ScrollPaddingRight(value)
        | CssProperty::ScrollPaddingBottom(value)
        | CssProperty::ScrollPaddingLeft(value) => fmt_len_auto(*value),
        CssProperty::ScrollMarginTop(px)
        | CssProperty::ScrollMarginRight(px)
        | CssProperty::ScrollMarginBottom(px)
        | CssProperty::ScrollMarginLeft(px) => format!("{}px", fmt_num(*px)),
        CssProperty::Visibility(Visibility::Collapse) => "collapse".to_string(),
        CssProperty::TableLayout(TableLayout::Auto) => "auto".to_string(),
        CssProperty::TableLayout(TableLayout::Fixed) => "fixed".to_string(),
        CssProperty::BorderCollapse(BorderCollapse::Separate) => "separate".to_string(),
        CssProperty::BorderCollapse(BorderCollapse::Collapse) => "collapse".to_string(),
        CssProperty::BorderSpacing([horizontal, vertical]) if horizontal == vertical => {
            format!("{}px", fmt_num(*horizontal))
        }
        CssProperty::BorderSpacing([horizontal, vertical]) => {
            format!("{}px {}px", fmt_num(*horizontal), fmt_num(*vertical))
        }
        CssProperty::CaptionSide(CaptionSide::Top) => "top".to_string(),
        CssProperty::CaptionSide(CaptionSide::Bottom) => "bottom".to_string(),
        CssProperty::EmptyCells(EmptyCells::Show) => "show".to_string(),
        CssProperty::EmptyCells(EmptyCells::Hide) => "hide".to_string(),
        _ => return None,
    };
    Some(out)
}

pub(super) fn fmt_track_components(components: &[TrackComponent]) -> String {
    if components.is_empty() {
        return "none".to_string();
    }
    components
        .iter()
        .map(|comp| match comp {
            TrackComponent::Single(size) => fmt_track_size(*size),
            TrackComponent::Repeat { count, tracks } => {
                let count = match count {
                    TrackRepeat::Count(n) => n.to_string(),
                    TrackRepeat::AutoFill => "auto-fill".to_string(),
                    TrackRepeat::AutoFit => "auto-fit".to_string(),
                };
                format!("repeat({count}, {})", fmt_track_sizes(tracks))
            }
            TrackComponent::LineNames(names) => format!("[{}]", names.join(" ")),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn fmt_track_sizes(tracks: &[TrackSize]) -> String {
    tracks.iter().copied().map(fmt_track_size).collect::<Vec<_>>().join(" ")
}

fn fmt_track_size(size: TrackSize) -> String {
    let min_matches_single = match size.max {
        TrackBreadth::Fr(_) | TrackBreadth::FitContent(_) => size.min == TrackBreadth::Auto,
        _ => size.min == size.max,
    };
    if min_matches_single {
        fmt_track_breadth(size.max)
    } else {
        format!(
            "minmax({}, {})",
            fmt_track_breadth(size.min),
            fmt_track_breadth(size.max)
        )
    }
}

fn fmt_track_breadth(b: TrackBreadth) -> String {
    match b {
        TrackBreadth::Px(px) => format!("{}px", fmt_num(px)),
        TrackBreadth::Percent(pct) => format!("{}%", fmt_num(pct)),
        TrackBreadth::Fr(fr) => format!("{}fr", fmt_num(fr)),
        TrackBreadth::MinContent => "min-content".to_string(),
        TrackBreadth::MaxContent => "max-content".to_string(),
        TrackBreadth::Auto => "auto".to_string(),
        TrackBreadth::FitContent(len) => format!("fit-content({})", fmt_len(len)),
    }
}

pub(super) fn fmt_background_image(image: &BackgroundImage) -> String {
    match image {
        BackgroundImage::None => "none".to_string(),
        BackgroundImage::Url(url) => format!("url({})", fmt_quoted_string(url)),
        BackgroundImage::Gradient(grad) => {
            let stops = grad
                .stops
                .iter()
                .map(|stop| match stop.position {
                    Some(pos) => format!("{} {}", fmt_color(stop.color), fmt_len(pos)),
                    None => fmt_color(stop.color),
                })
                .collect::<Vec<_>>()
                .join(", ");
            let prefix = if grad.repeating { "repeating-" } else { "" };
            let interp = fmt_gradient_interpolation(grad.color_space, grad.hue_interpolation);
            match grad.geometry {
                GradientGeometry::Linear { direction } => {
                    let dir = match direction {
                        LinearDirection::Angle(angle) => format!("{}deg", fmt_num(angle.degrees())),
                        LinearDirection::Corner { right, bottom } => {
                            let h = if right { "right" } else { "left" };
                            let v = if bottom { "bottom" } else { "top" };
                            format!("to {v} {h}")
                        }
                    };
                    format!("{prefix}linear-gradient({dir}{interp}, {stops})")
                }
                GradientGeometry::Radial { shape, center } => {
                    let shape = match shape {
                        UIRadialGradientShape::Circle => "circle",
                        UIRadialGradientShape::Ellipse => "ellipse",
                    };
                    format!(
                        "{prefix}radial-gradient({shape} at {}{interp}, {stops})",
                        fmt_background_position(center)
                    )
                }
                GradientGeometry::Conic { from, center } => format!(
                    "{prefix}conic-gradient(from {}deg at {}{interp}, {stops})",
                    fmt_num(from.degrees()),
                    fmt_background_position(center)
                ),
            }
        }
    }
}

fn fmt_gradient_interpolation(space: GradientColorSpace, hue: HueInterpolation) -> String {
    if space == GradientColorSpace::Srgb {
        return String::new();
    }
    let space_str = match space {
        GradientColorSpace::Srgb => "srgb",
        GradientColorSpace::SrgbLinear => "srgb-linear",
        GradientColorSpace::Oklab => "oklab",
        GradientColorSpace::Oklch => "oklch",
        GradientColorSpace::Hsl => "hsl",
        GradientColorSpace::Hwb => "hwb",
    };
    let polar = matches!(
        space,
        GradientColorSpace::Oklch | GradientColorSpace::Hsl | GradientColorSpace::Hwb
    );
    if polar && hue != HueInterpolation::Shorter {
        let hue_str = match hue {
            HueInterpolation::Shorter => "shorter",
            HueInterpolation::Longer => "longer",
            HueInterpolation::Increasing => "increasing",
            HueInterpolation::Decreasing => "decreasing",
        };
        format!(" in {space_str} {hue_str} hue")
    } else {
        format!(" in {space_str}")
    }
}

pub(super) fn fmt_background_size(size: BackgroundSize) -> String {
    match size {
        BackgroundSize::Cover => "cover".to_string(),
        BackgroundSize::Contain => "contain".to_string(),
        BackgroundSize::Explicit { width, height } => {
            let w = fmt_bg_size_val(width);
            let h = fmt_bg_size_val(height);
            if width == height { w } else { format!("{w} {h}") }
        }
    }
}

fn fmt_bg_size_val(val: BackgroundSizeValue) -> String {
    match val {
        BackgroundSizeValue::Auto => "auto".to_string(),
        BackgroundSizeValue::Length(len) => fmt_len(len),
    }
}

pub(super) fn fmt_background_position(pos: BackgroundPosition) -> String {
    let x = fmt_pos_axis(pos.x, "left", "right");
    let y = fmt_pos_axis(pos.y, "top", "bottom");
    format!("{x} {y}")
}

fn fmt_pos_axis(axis: BackgroundPositionAxis, start: &str, end: &str) -> String {
    match axis {
        BackgroundPositionAxis::Offset(len) => fmt_len(len),
        BackgroundPositionAxis::Start(len) => format!("{start} {}", fmt_len(len)),
        BackgroundPositionAxis::End(len) => format!("{end} {}", fmt_len(len)),
    }
}

pub(super) fn fmt_background_repeat(repeat: BackgroundRepeat) -> String {
    let x = fmt_repeat_style(repeat.x);
    let y = fmt_repeat_style(repeat.y);
    if repeat.x == repeat.y {
        x.to_string()
    } else {
        format!("{x} {y}")
    }
}

pub(super) fn fmt_border_style(v: BorderStyle) -> &'static str {
    match v {
        BorderStyle::None => "none",
        BorderStyle::Hidden => "hidden",
        BorderStyle::Solid => "solid",
        BorderStyle::Dotted => "dotted",
        BorderStyle::Dashed => "dashed",
        BorderStyle::Double => "double",
    }
}

pub(super) fn fmt_float(v: Float) -> &'static str {
    match v {
        Float::None => "none",
        Float::Left => "left",
        Float::Right => "right",
    }
}

pub(super) fn fmt_clear(v: Clear) -> &'static str {
    match v {
        Clear::None => "none",
        Clear::Left => "left",
        Clear::Right => "right",
        Clear::Both => "both",
    }
}

pub(super) fn fmt_vertical_align(v: VerticalAlign) -> String {
    match v {
        VerticalAlign::Baseline => "baseline".to_string(),
        VerticalAlign::Top => "top".to_string(),
        VerticalAlign::Middle => "middle".to_string(),
        VerticalAlign::Bottom => "bottom".to_string(),
        VerticalAlign::Sub => "sub".to_string(),
        VerticalAlign::Super => "super".to_string(),
        VerticalAlign::TextTop => "text-top".to_string(),
        VerticalAlign::TextBottom => "text-bottom".to_string(),
        VerticalAlign::Length(len) => fmt_len(len),
    }
}

pub(super) fn fmt_list<T>(items: &[T], mut fmt_item: impl FnMut(&T) -> String) -> String {
    items.iter().map(&mut fmt_item).collect::<Vec<_>>().join(", ")
}

pub(super) fn fmt_background_box(v: BackgroundBox) -> &'static str {
    match v {
        BackgroundBox::BorderBox => "border-box",
        BackgroundBox::PaddingBox => "padding-box",
        BackgroundBox::ContentBox => "content-box",
    }
}

pub(super) fn fmt_mask_clip(v: MaskClip) -> &'static str {
    match v {
        MaskClip::BorderBox => "border-box",
        MaskClip::PaddingBox => "padding-box",
        MaskClip::ContentBox => "content-box",
        MaskClip::NoClip => "no-clip",
    }
}

pub(super) fn fmt_list_style_type(v: ListStyleType) -> &'static str {
    match v {
        ListStyleType::Disc => "disc",
        ListStyleType::Circle => "circle",
        ListStyleType::Square => "square",
        ListStyleType::Decimal => "decimal",
        ListStyleType::None => "none",
        ListStyleType::DisclosureClosed => "disclosure-closed",
        ListStyleType::DisclosureOpen => "disclosure-open",
    }
}

pub(super) fn fmt_scroll_snap_type(v: ScrollSnapType) -> String {
    match v {
        ScrollSnapType::None => "none".to_string(),
        ScrollSnapType::Typed { axis, strictness } => {
            let axis = match axis {
                ScrollSnapAxis::X => "x",
                ScrollSnapAxis::Y => "y",
                ScrollSnapAxis::Block => "block",
                ScrollSnapAxis::Inline => "inline",
                ScrollSnapAxis::Both => "both",
            };
            match strictness {
                ScrollSnapStrictness::Proximity => axis.to_string(),
                ScrollSnapStrictness::Mandatory => format!("{axis} mandatory"),
            }
        }
    }
}

fn fmt_scroll_snap_align_val(v: ScrollSnapAlignValue) -> &'static str {
    match v {
        ScrollSnapAlignValue::None => "none",
        ScrollSnapAlignValue::Start => "start",
        ScrollSnapAlignValue::End => "end",
        ScrollSnapAlignValue::Center => "center",
    }
}

pub(super) fn fmt_scroll_snap_align(v: ScrollSnapAlign) -> String {
    if v.block == v.inline {
        fmt_scroll_snap_align_val(v.block).to_string()
    } else {
        format!(
            "{} {}",
            fmt_scroll_snap_align_val(v.block),
            fmt_scroll_snap_align_val(v.inline)
        )
    }
}

fn fmt_repeat_style(style: UIBackgroundRepeatStyle) -> &'static str {
    match style {
        UIBackgroundRepeatStyle::Repeat => "repeat",
        UIBackgroundRepeatStyle::NoRepeat => "no-repeat",
        UIBackgroundRepeatStyle::Space => "space",
        UIBackgroundRepeatStyle::Round => "round",
    }
}

pub(super) fn fmt_box_shadows(shadows: &[BoxShadow]) -> String {
    if shadows.is_empty() {
        return "none".to_string();
    }
    shadows
        .iter()
        .map(|s| {
            let prefix = if s.inset { "inset " } else { "" };
            format!(
                "{prefix}{}px {}px {}px {}px {}",
                fmt_num(s.offset_x),
                fmt_num(s.offset_y),
                fmt_num(s.blur_radius),
                fmt_num(s.spread_radius),
                fmt_color_or_current(s.color)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn fmt_transform_list(list: &TransformList) -> String {
    if list.is_none() {
        return "none".to_string();
    }
    list.ops()
        .iter()
        .map(|op| match op {
            TransformOp::Translate(x, y) => format!("translate({}, {})", fmt_len(*x), fmt_len(*y)),
            TransformOp::Scale(x, y) => format!("scale({}, {})", fmt_num(*x), fmt_num(*y)),
            TransformOp::Rotate(angle) => format!("rotate({}deg)", fmt_num(angle.degrees())),
            TransformOp::TranslateZ(z) => format!("translateZ({}px)", fmt_num(*z)),
            TransformOp::Scale3d(x, y, z) => format!("scale3d({}, {}, {})", fmt_num(*x), fmt_num(*y), fmt_num(*z)),
            TransformOp::Rotate3d([x, y, z], angle) => format!(
                "rotate3d({}, {}, {}, {}deg)",
                fmt_num(*x),
                fmt_num(*y),
                fmt_num(*z),
                fmt_num(angle.degrees())
            ),
            TransformOp::Perspective(d) => format!("perspective({}px)", fmt_num(*d)),
            TransformOp::Matrix3d(m) => {
                let vals = m.iter().copied().map(fmt_num).collect::<Vec<_>>().join(", ");
                format!("matrix3d({vals})")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn fmt_border_image_slice(sides: &Sides<BorderImageSliceValue>, fill: bool) -> String {
    let fmt_val = |v: BorderImageSliceValue| match v {
        BorderImageSliceValue::Number(n) => fmt_num(n),
        BorderImageSliceValue::Percent(pct) => format!("{}%", fmt_num(pct)),
    };
    let base = format!(
        "{} {} {} {}",
        fmt_val(sides.top),
        fmt_val(sides.right),
        fmt_val(sides.bottom),
        fmt_val(sides.left)
    );
    if fill { format!("{base} fill") } else { base }
}

pub(super) fn fmt_border_image_width(sides: &Sides<BorderImageWidthValue>) -> String {
    let fmt_val = |v: BorderImageWidthValue| match v {
        BorderImageWidthValue::Px(px) => format!("{}px", fmt_num(px)),
        BorderImageWidthValue::Number(n) => fmt_num(n),
        BorderImageWidthValue::Auto => "auto".to_string(),
    };
    format!(
        "{} {} {} {}",
        fmt_val(sides.top),
        fmt_val(sides.right),
        fmt_val(sides.bottom),
        fmt_val(sides.left)
    )
}

pub(super) fn fmt_clip_path(clip: &ClipPath) -> String {
    match clip {
        ClipPath::None => "none".to_string(),
        ClipPath::Inset { insets, radii } => {
            let mut out = format!(
                "inset({} {} {} {}",
                fmt_len(insets.top),
                fmt_len(insets.right),
                fmt_len(insets.bottom),
                fmt_len(insets.left)
            );
            let zero = [
                crate::property::LengthPercentage::Px(0.0),
                crate::property::LengthPercentage::Px(0.0),
            ];
            let has_radii = radii.top_left != zero
                || radii.top_right != zero
                || radii.bottom_right != zero
                || radii.bottom_left != zero;
            if has_radii {
                out.push_str(&format!(
                    " round {} {} {} {} / {} {} {} {}",
                    fmt_len(radii.top_left[0]),
                    fmt_len(radii.top_right[0]),
                    fmt_len(radii.bottom_right[0]),
                    fmt_len(radii.bottom_left[0]),
                    fmt_len(radii.top_left[1]),
                    fmt_len(radii.top_right[1]),
                    fmt_len(radii.bottom_right[1]),
                    fmt_len(radii.bottom_left[1]),
                ));
            }
            out.push(')');
            out
        }
        ClipPath::Circle { radius, at } => {
            format!(
                "circle({} at {})",
                fmt_shape_radius(*radius),
                fmt_background_position(*at)
            )
        }
        ClipPath::Ellipse { radii, at } => format!(
            "ellipse({} {} at {})",
            fmt_shape_radius(radii[0]),
            fmt_shape_radius(radii[1]),
            fmt_background_position(*at)
        ),
        ClipPath::Polygon { rule, points } => {
            let rule_prefix = match rule {
                UIFillRule::NonZero => "",
                UIFillRule::EvenOdd => "evenodd, ",
            };
            let pts = points
                .iter()
                .map(|[x, y]| format!("{} {}", fmt_len(*x), fmt_len(*y)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("polygon({rule_prefix}{pts})")
        }
    }
}

fn fmt_shape_radius(r: ShapeRadius) -> String {
    match r {
        ShapeRadius::ClosestSide => "closest-side".to_string(),
        ShapeRadius::FarthestSide => "farthest-side".to_string(),
        ShapeRadius::Length(len) => fmt_len(len),
    }
}

pub(super) fn fmt_filters(list: &FilterList) -> String {
    if list.is_none() {
        return "none".to_string();
    }
    list.ops()
        .iter()
        .map(|op| match op {
            FilterOp::Blur(r) => format!("blur({}px)", fmt_num(*r)),
            FilterOp::Brightness(v) => format!("brightness({})", fmt_num(*v)),
            FilterOp::Contrast(v) => format!("contrast({})", fmt_num(*v)),
            FilterOp::Grayscale(v) => format!("grayscale({})", fmt_num(*v)),
            FilterOp::Opacity(v) => format!("opacity({})", fmt_num(*v)),
            FilterOp::Saturate(v) => format!("saturate({})", fmt_num(*v)),
            FilterOp::Sepia(v) => format!("sepia({})", fmt_num(*v)),
            FilterOp::Invert(v) => format!("invert({})", fmt_num(*v)),
            FilterOp::HueRotate(a) => format!("hue-rotate({}deg)", fmt_num(a.degrees())),
            FilterOp::DropShadow(s) => format!(
                "drop-shadow({}px {}px {}px {})",
                fmt_num(s.offset_x),
                fmt_num(s.offset_y),
                fmt_num(s.blur_radius),
                fmt_color_or_current(s.color)
            ),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn fmt_position_area(area: PositionArea) -> &'static str {
    match area {
        PositionArea::None => "none",
        PositionArea::Area {
            side: PositionSide::Top,
            alignment: PositionAlignment::Center,
        } => "top",
        PositionArea::Area {
            side: PositionSide::Top,
            alignment: PositionAlignment::Start,
        } => "top span-right",
        PositionArea::Area {
            side: PositionSide::Top,
            alignment: PositionAlignment::End,
        } => "top span-left",
        PositionArea::Area {
            side: PositionSide::Bottom,
            alignment: PositionAlignment::Center,
        } => "bottom",
        PositionArea::Area {
            side: PositionSide::Bottom,
            alignment: PositionAlignment::Start,
        } => "bottom span-right",
        PositionArea::Area {
            side: PositionSide::Bottom,
            alignment: PositionAlignment::End,
        } => "bottom span-left",
        PositionArea::Area {
            side: PositionSide::Left,
            alignment: PositionAlignment::Center,
        } => "left",
        PositionArea::Area {
            side: PositionSide::Left,
            alignment: PositionAlignment::Start,
        } => "left span-bottom",
        PositionArea::Area {
            side: PositionSide::Left,
            alignment: PositionAlignment::End,
        } => "left span-top",
        PositionArea::Area {
            side: PositionSide::Right,
            alignment: PositionAlignment::Center,
        } => "right",
        PositionArea::Area {
            side: PositionSide::Right,
            alignment: PositionAlignment::Start,
        } => "right span-bottom",
        PositionArea::Area {
            side: PositionSide::Right,
            alignment: PositionAlignment::End,
        } => "right span-top",
    }
}

pub(super) fn fmt_position_try_fallbacks(fallbacks: PositionTryFallbacks) -> &'static str {
    match (fallbacks.flip_block, fallbacks.flip_inline) {
        (false, false) => "none",
        (true, false) => "flip-block",
        (false, true) => "flip-inline",
        (true, true) => "flip-block flip-inline",
    }
}

pub(super) fn fmt_interest_delay(delay: InterestDelay) -> String {
    match delay {
        InterestDelay::Normal => "normal".to_string(),
        InterestDelay::Seconds(seconds) => format!("{}s", fmt_num(seconds)),
    }
}

pub(super) fn fmt_stroke_linecap(cap: crate::property::StrokeLinecap) -> &'static str {
    match cap {
        crate::property::StrokeLinecap::Butt => "butt",
        crate::property::StrokeLinecap::Round => "round",
        crate::property::StrokeLinecap::Square => "square",
    }
}

pub(super) fn fmt_stroke_linejoin(join: crate::property::StrokeLinejoin) -> &'static str {
    match join {
        crate::property::StrokeLinejoin::Miter => "miter",
        crate::property::StrokeLinejoin::Round => "round",
        crate::property::StrokeLinejoin::Bevel => "bevel",
    }
}
