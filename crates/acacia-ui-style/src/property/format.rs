//! Canonical CSS value formatting for [`CssProperty`] declarations.

use std::fmt;

use acacia_core::Color;
use acacia_curve::{Ease, StepPosition};
use acacia_text::{
    Direction, FontStyle, OverflowWrap, TextDecorationLine, TextDecorationStyle, TextDecorationThickness,
    TextTransform, UnicodeBidi, WhiteSpace, WordBreak,
};
use acacia_ui_api::{UIBlendMode, UIFillRule, UIImageSampler, UIObjectFit};

use crate::property::registry::descriptor;

use super::declaration::CssProperty;
use super::{
    AlignContent, AlignItems, AnchorName, Appearance, AutoColor, BoxDecorationBreak, BoxSizing, ColorOrCurrent,
    ContainIntrinsicBlockSize, ContainerType, CornerRadius, Cursor, Display, FillMode, FlexDirection, FlexWrap,
    GeneratedContent, GeneratedContentPart, GridAutoFlow, GridEdge, GridTemplateAreas, Isolation, IterationCount,
    JustifyContent, LengthPercentage, LengthPercentageAuto, LineHeight, ListStylePosition, MaskMode, NavTarget,
    OutlineStyle, Overflow, OverflowAnchor, Overscroll, PlayState, PlaybackDirection, PointerEvents, Position,
    PositionAnchor, ScrollBehavior, ScrollbarColors, ScrollbarGutter, ScrollbarWidth, SvgPaint, TextAlignSpec,
    TextDecorationSkipInk, TextFit, TextFitMethod, TextOverflow, TextRendering, TextShadow, TextSpacing, TouchAction,
    UserSelect, Visibility, ZIndex,
};
use crate::MaterialSource;

mod compound;

impl CssProperty {
    /// Formats this declaration's value as valid CSS text.
    pub fn format_css(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for CssProperty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format_property(self))
    }
}

fn format_property(property: &CssProperty) -> String {
    if let Some(out) = fmt_layout_property(property)
        .or_else(|| fmt_box_and_text_property(property))
        .or_else(|| fmt_visual_and_transform_property(property))
        .or_else(|| fmt_interaction_and_scrollbar_property(property))
        .or_else(|| compound::fmt_scroll_and_table_property(property))
    {
        return out;
    }
    fmt_motion_and_cue_property(property)
}

fn fmt_layout_property(property: &CssProperty) -> Option<String> {
    let out = match property {
        CssProperty::Display(value) => fmt_display(*value).to_string(),
        CssProperty::FlexDirection(value) => fmt_flex_direction(*value).to_string(),
        CssProperty::JustifyContent(value) => fmt_justify_content(*value).to_string(),
        CssProperty::JustifyItems(value) => fmt_align_items(*value).to_string(),
        CssProperty::JustifySelf(value) => value.map_or_else(|| "auto".to_string(), |v| fmt_align_items(v).to_string()),
        CssProperty::AlignItems(value) => fmt_align_items(*value).to_string(),
        CssProperty::AlignSelf(value) => value.map_or_else(|| "auto".to_string(), |v| fmt_align_items(v).to_string()),
        CssProperty::FlexGrow(value) | CssProperty::FlexShrink(value) | CssProperty::HitTestAlpha(value) => {
            fmt_num(*value)
        }
        CssProperty::FlexBasis(value)
        | CssProperty::Width(value)
        | CssProperty::Height(value)
        | CssProperty::MinWidth(value)
        | CssProperty::MaxWidth(value)
        | CssProperty::MinHeight(value)
        | CssProperty::MaxHeight(value) => fmt_len_auto(*value),
        CssProperty::FlexWrap(value) => fmt_flex_wrap(*value).to_string(),
        CssProperty::AlignContent(value) => fmt_align_content(*value).to_string(),
        CssProperty::RowGap(value) | CssProperty::ColumnGap(value) => fmt_len(*value),
        CssProperty::Order(value) => value.to_string(),
        CssProperty::BoxSizing(BoxSizing::ContentBox) => "content-box".to_string(),
        CssProperty::BoxSizing(BoxSizing::BorderBox) => "border-box".to_string(),
        CssProperty::ContainIntrinsicBlockSize(ContainIntrinsicBlockSize::None) => "none".to_string(),
        CssProperty::ContainIntrinsicBlockSize(ContainIntrinsicBlockSize::Length(px)) => {
            format!("{}px", fmt_num(*px))
        }
        CssProperty::ContainIntrinsicBlockSize(ContainIntrinsicBlockSize::AutoLength(px)) => {
            format!("auto {}px", fmt_num(*px))
        }
        CssProperty::AspectRatio(value) => value.map_or_else(|| "auto".to_string(), fmt_num),
        CssProperty::GridTemplateColumns(value) | CssProperty::GridTemplateRows(value) => {
            compound::fmt_track_components(value)
        }
        CssProperty::GridRowStart(value)
        | CssProperty::GridRowEnd(value)
        | CssProperty::GridColumnStart(value)
        | CssProperty::GridColumnEnd(value) => fmt_grid_edge(value),
        CssProperty::GridTemplateAreas(areas) => fmt_grid_template_areas(areas),
        CssProperty::GridAutoColumns(value) | CssProperty::GridAutoRows(value) => compound::fmt_track_sizes(value),
        CssProperty::GridAutoFlow(value) => fmt_grid_auto_flow(*value).to_string(),
        CssProperty::Position(Position::Static) => "static".to_string(),
        CssProperty::Position(Position::Relative) => "relative".to_string(),
        CssProperty::Position(Position::Absolute) => "absolute".to_string(),
        CssProperty::Position(Position::Fixed) => "fixed".to_string(),
        CssProperty::Position(Position::Sticky) => "sticky".to_string(),
        CssProperty::Float(value) => compound::fmt_float(*value).to_string(),
        CssProperty::Clear(value) => compound::fmt_clear(*value).to_string(),
        CssProperty::VerticalAlign(value) => compound::fmt_vertical_align(*value),
        CssProperty::BoxDecorationBreak(BoxDecorationBreak::Slice) => "slice".to_string(),
        CssProperty::BoxDecorationBreak(BoxDecorationBreak::Clone) => "clone".to_string(),
        CssProperty::Isolation(Isolation::Auto) => "auto".to_string(),
        CssProperty::Isolation(Isolation::Isolate) => "isolate".to_string(),
        CssProperty::ZIndex(ZIndex::Auto) => "auto".to_string(),
        CssProperty::ZIndex(ZIndex::Integer(n)) => n.to_string(),
        CssProperty::Top(value) | CssProperty::Right(value) | CssProperty::Bottom(value) | CssProperty::Left(value) => {
            fmt_len_auto(*value)
        }
        _ => return None,
    };
    Some(out)
}

fn fmt_box_and_text_property(property: &CssProperty) -> Option<String> {
    let out = match property {
        CssProperty::MarginTop(value)
        | CssProperty::MarginRight(value)
        | CssProperty::MarginBottom(value)
        | CssProperty::MarginLeft(value) => fmt_len_auto(*value),
        CssProperty::PaddingTop(value)
        | CssProperty::PaddingRight(value)
        | CssProperty::PaddingBottom(value)
        | CssProperty::PaddingLeft(value)
        | CssProperty::BorderTopWidth(value)
        | CssProperty::BorderRightWidth(value)
        | CssProperty::BorderBottomWidth(value)
        | CssProperty::BorderLeftWidth(value) => fmt_len(*value),
        CssProperty::BorderTopLeftRadius(value)
        | CssProperty::BorderTopRightRadius(value)
        | CssProperty::BorderBottomRightRadius(value)
        | CssProperty::BorderBottomLeftRadius(value) => fmt_corner_radius(*value),
        CssProperty::TextIndent(value) => fmt_len(*value),
        CssProperty::BorderTopStyle(value)
        | CssProperty::BorderRightStyle(value)
        | CssProperty::BorderBottomStyle(value)
        | CssProperty::BorderLeftStyle(value) => compound::fmt_border_style(*value).to_string(),
        CssProperty::AccentColor(value) => fmt_auto_color(*value),
        CssProperty::Color(value) | CssProperty::BackgroundColor(value) => fmt_color(*value),
        CssProperty::Fill(value) | CssProperty::Stroke(value) => fmt_svg_paint(*value),
        CssProperty::StrokeLinecap(value) => compound::fmt_stroke_linecap(*value).to_string(),
        CssProperty::StrokeLinejoin(value) => compound::fmt_stroke_linejoin(*value).to_string(),
        CssProperty::FontFamily(value) => fmt_font_family(value),
        CssProperty::FontSize(value) => fmt_len(*value),
        CssProperty::FontWeight(value) => value.to_string(),
        CssProperty::LineHeight(value) => fmt_line_height(*value),
        CssProperty::LetterSpacing(value) | CssProperty::WordSpacing(value) => fmt_text_spacing(*value),
        CssProperty::TextAlign(value) => fmt_text_align_spec(*value).to_string(),
        CssProperty::WhiteSpace(value) => fmt_white_space(*value).to_string(),
        CssProperty::OverflowWrap(OverflowWrap::Normal) => "normal".to_string(),
        CssProperty::OverflowWrap(OverflowWrap::BreakWord) => "break-word".to_string(),
        CssProperty::OverflowWrap(OverflowWrap::Anywhere) => "anywhere".to_string(),
        CssProperty::WordBreak(WordBreak::Normal) => "normal".to_string(),
        CssProperty::WordBreak(WordBreak::BreakAll) => "break-all".to_string(),
        CssProperty::WordBreak(WordBreak::KeepAll) => "keep-all".to_string(),
        CssProperty::TextOverflow(TextOverflow::Clip) => "clip".to_string(),
        CssProperty::TextOverflow(TextOverflow::Ellipsis) => "ellipsis".to_string(),
        CssProperty::TextDecorationLine(value) => fmt_text_decoration_line(*value),
        CssProperty::TextDecorationColor(value)
        | CssProperty::OutlineColor(value)
        | CssProperty::TextStrokeColor(value)
        | CssProperty::TextFillColor(value)
        | CssProperty::BorderTopColor(value)
        | CssProperty::BorderRightColor(value)
        | CssProperty::BorderBottomColor(value)
        | CssProperty::BorderLeftColor(value) => fmt_color_or_current(*value),
        CssProperty::TextDecorationThickness(TextDecorationThickness::Auto) => "auto".to_string(),
        CssProperty::TextDecorationThickness(TextDecorationThickness::Px(px)) => format!("{}px", fmt_num(*px)),
        CssProperty::TextDecorationStyle(value) => fmt_text_decoration_style(*value).to_string(),
        CssProperty::TextUnderlineOffset(value) => fmt_len_auto(*value),
        CssProperty::TextDecorationSkipInk(TextDecorationSkipInk::Auto) => "auto".to_string(),
        CssProperty::TextDecorationSkipInk(TextDecorationSkipInk::None) => "none".to_string(),
        CssProperty::ListStyleType(value) => compound::fmt_list_style_type(*value).to_string(),
        CssProperty::ListStylePosition(ListStylePosition::Outside) => "outside".to_string(),
        CssProperty::ListStylePosition(ListStylePosition::Inside) => "inside".to_string(),
        CssProperty::Direction(Direction::Ltr) => "ltr".to_string(),
        CssProperty::Direction(Direction::Rtl) => "rtl".to_string(),
        CssProperty::UnicodeBidi(value) => fmt_unicode_bidi(*value).to_string(),
        CssProperty::TextTransform(value) => fmt_text_transform(*value).to_string(),
        CssProperty::FontStyle(FontStyle::Normal) => "normal".to_string(),
        CssProperty::FontStyle(FontStyle::Italic) => "italic".to_string(),
        CssProperty::FontStyle(FontStyle::Oblique) => "oblique".to_string(),
        CssProperty::TextShadow(shadow) => fmt_text_shadow(*shadow),
        CssProperty::TextFit(TextFit::None) => "none".to_string(),
        CssProperty::TextFit(TextFit::Fit {
            method,
            consistent,
            limit_percent,
        }) => {
            let mut out = match method {
                TextFitMethod::Grow => "grow".to_string(),
                TextFitMethod::Shrink => "shrink".to_string(),
            };
            if *consistent {
                out.push_str(" consistent");
            }
            if let Some(pct) = limit_percent {
                out.push_str(&format!(" {}%", fmt_num(*pct)));
            }
            out
        }
        CssProperty::TextRendering(value) => fmt_text_rendering(*value).to_string(),
        _ => return None,
    };
    Some(out)
}

fn fmt_visual_and_transform_property(property: &CssProperty) -> Option<String> {
    let out = match property {
        CssProperty::Opacity(value) => fmt_num(*value),
        CssProperty::Visibility(Visibility::Visible) => "visible".to_string(),
        CssProperty::Visibility(Visibility::Hidden) => "hidden".to_string(),
        CssProperty::BackgroundImage(images) => compound::fmt_list(images, compound::fmt_background_image),
        CssProperty::MaskImage(image) => compound::fmt_background_image(image),
        CssProperty::BackgroundSize(sizes) => compound::fmt_list(sizes, |s| compound::fmt_background_size(*s)),
        CssProperty::MaskSize(size) => compound::fmt_background_size(*size),
        CssProperty::BackgroundPosition(positions) => {
            compound::fmt_list(positions, |p| compound::fmt_background_position(*p))
        }
        CssProperty::MaskPosition(pos) | CssProperty::ObjectPosition(pos) => compound::fmt_background_position(*pos),
        CssProperty::BackgroundRepeat(repeats) => compound::fmt_list(repeats, |r| compound::fmt_background_repeat(*r)),
        CssProperty::MaskRepeat(repeat) => compound::fmt_background_repeat(*repeat),
        CssProperty::BackgroundOrigin(boxes) | CssProperty::BackgroundClip(boxes) => {
            compound::fmt_list(boxes, |b| compound::fmt_background_box(*b).to_string())
        }
        CssProperty::MaskOrigin(value) => compound::fmt_background_box(*value).to_string(),
        CssProperty::MaskClip(value) => compound::fmt_mask_clip(*value).to_string(),
        CssProperty::ObjectFit(value) => fmt_object_fit(*value).to_string(),
        CssProperty::ImageRendering(UIImageSampler::Smooth) => "auto".to_string(),
        CssProperty::ImageRendering(UIImageSampler::Pixelated) => "pixelated".to_string(),
        CssProperty::BoxShadow(shadows) => compound::fmt_box_shadows(shadows),
        CssProperty::Content(GeneratedContent::None) => "none".to_string(),
        CssProperty::Content(GeneratedContent::Normal) => "normal".to_string(),
        CssProperty::Content(GeneratedContent::Text(text)) => fmt_quoted_string(text),
        CssProperty::Content(GeneratedContent::Attr(name)) => format!("attr({name})"),
        CssProperty::Content(GeneratedContent::Parts(parts)) => parts
            .iter()
            .map(|part| match part {
                GeneratedContentPart::Text(text) => fmt_quoted_string(text),
                GeneratedContentPart::Attr(name) => format!("attr({name})"),
            })
            .collect::<Vec<_>>()
            .join(" "),
        CssProperty::Transform(list) => compound::fmt_transform_list(list),
        CssProperty::TransformOrigin(origin) | CssProperty::PerspectiveOrigin(origin) => {
            format!("{} {}", fmt_len(origin.x), fmt_len(origin.y))
        }
        CssProperty::Translate(translate) => format!("{} {}", fmt_len(translate.x), fmt_len(translate.y)),
        CssProperty::Scale(scale) => {
            if (scale.x - scale.y).abs() < 1e-6 {
                fmt_num(scale.x)
            } else {
                format!("{} {}", fmt_num(scale.x), fmt_num(scale.y))
            }
        }
        CssProperty::Rotate(angle) => format!("{}deg", fmt_num(angle.degrees())),
        CssProperty::Perspective(crate::transform::Perspective::None) => "none".to_string(),
        CssProperty::Perspective(crate::transform::Perspective::Distance(d)) => format!("{}px", fmt_num(*d)),
        CssProperty::BackfaceVisibility(crate::transform::BackfaceVisibility::Visible) => "visible".to_string(),
        CssProperty::BackfaceVisibility(crate::transform::BackfaceVisibility::Hidden) => "hidden".to_string(),
        CssProperty::BorderImageSource(src) => fmt_border_image_source(src),
        CssProperty::BorderImageSlice((sides, fill)) => compound::fmt_border_image_slice(sides, *fill),
        CssProperty::BorderImageWidth(sides) => compound::fmt_border_image_width(sides),
        CssProperty::BorderImageRepeat(crate::property::BorderImageRepeat::Stretch) => "stretch".to_string(),
        CssProperty::OutlineWidth(w) | CssProperty::OutlineOffset(w) | CssProperty::TextStrokeWidth(w) => {
            format!("{}px", fmt_num(*w))
        }
        CssProperty::OutlineStyle(value) => fmt_outline_style(*value).to_string(),
        CssProperty::ClipPath(clip) => compound::fmt_clip_path(clip),
        CssProperty::MaskMode(MaskMode::MatchSource) => "match-source".to_string(),
        CssProperty::MaskMode(MaskMode::Alpha) => "alpha".to_string(),
        CssProperty::MaskMode(MaskMode::Luminance) => "luminance".to_string(),
        CssProperty::FillRule(UIFillRule::NonZero) => "nonzero".to_string(),
        CssProperty::FillRule(UIFillRule::EvenOdd) => "evenodd".to_string(),
        CssProperty::Filter(list) | CssProperty::BackdropFilter(list) => compound::fmt_filters(list),
        CssProperty::MixBlendMode(mode) => fmt_blend_mode(*mode).to_string(),
        CssProperty::Material(MaterialSource::None) => "none".to_string(),
        CssProperty::Material(MaterialSource::Url(url)) => format!("url({})", fmt_quoted_string(url)),
        CssProperty::Material(MaterialSource::Asset(id)) => {
            format!("url({})", fmt_quoted_string(&format!("asset:{id}")))
        }
        _ => return None,
    };
    Some(out)
}

fn fmt_interaction_and_scrollbar_property(property: &CssProperty) -> Option<String> {
    let out = match property {
        CssProperty::OverflowX(value) | CssProperty::OverflowY(value) => fmt_overflow(*value).to_string(),
        CssProperty::OverscrollBehaviorX(Overscroll::Auto) | CssProperty::OverscrollBehaviorY(Overscroll::Auto) => {
            "auto".to_string()
        }
        CssProperty::OverscrollBehaviorX(Overscroll::Contain)
        | CssProperty::OverscrollBehaviorY(Overscroll::Contain) => "contain".to_string(),
        CssProperty::OverscrollBehaviorX(Overscroll::None) | CssProperty::OverscrollBehaviorY(Overscroll::None) => {
            "none".to_string()
        }
        CssProperty::ScrollbarWidth(ScrollbarWidth::Auto) => "auto".to_string(),
        CssProperty::ScrollbarWidth(ScrollbarWidth::Thin) => "thin".to_string(),
        CssProperty::ScrollbarWidth(ScrollbarWidth::None) => "none".to_string(),
        CssProperty::ScrollbarColor(ScrollbarColors::Auto) => "auto".to_string(),
        CssProperty::ScrollbarColor(ScrollbarColors::Custom { thumb, track }) => {
            format!("{} {}", fmt_color(*thumb), fmt_color(*track))
        }
        CssProperty::ScrollbarGutter(ScrollbarGutter::Auto) => "auto".to_string(),
        CssProperty::ScrollbarGutter(ScrollbarGutter::Stable) => "stable".to_string(),
        CssProperty::ScrollbarGutter(ScrollbarGutter::StableBothEdges) => "stable both-edges".to_string(),
        CssProperty::ScrollBehavior(ScrollBehavior::Auto) => "auto".to_string(),
        CssProperty::ScrollBehavior(ScrollBehavior::Smooth) => "smooth".to_string(),
        CssProperty::ScrollSnapType(value) => compound::fmt_scroll_snap_type(*value),
        CssProperty::ScrollSnapAlign(value) => compound::fmt_scroll_snap_align(*value),
        CssProperty::OverflowAnchor(OverflowAnchor::Auto) => "auto".to_string(),
        CssProperty::OverflowAnchor(OverflowAnchor::None) => "none".to_string(),
        CssProperty::AnchorName(AnchorName(names)) => {
            if names.is_empty() {
                "none".to_string()
            } else {
                names.join(", ")
            }
        }
        CssProperty::PositionAnchor(PositionAnchor::Auto) => "auto".to_string(),
        CssProperty::PositionAnchor(PositionAnchor::None) => "none".to_string(),
        CssProperty::PositionAnchor(PositionAnchor::Name(name)) => name.clone(),
        CssProperty::PositionArea(area) => compound::fmt_position_area(*area).to_string(),
        CssProperty::PositionTryFallbacks(fallbacks) => compound::fmt_position_try_fallbacks(*fallbacks).to_string(),
        CssProperty::InterestDelayStart(delay) | CssProperty::InterestDelayEnd(delay) => {
            compound::fmt_interest_delay(*delay)
        }
        CssProperty::NavUp(target)
        | CssProperty::NavRight(target)
        | CssProperty::NavDown(target)
        | CssProperty::NavLeft(target) => match target {
            NavTarget::Auto => "auto".to_string(),
            NavTarget::Id(id) => id.clone(),
        },
        CssProperty::ContainerType(ContainerType::Normal) => "normal".to_string(),
        CssProperty::ContainerType(ContainerType::InlineSize) => "inline-size".to_string(),
        CssProperty::ContainerType(ContainerType::Size) => "size".to_string(),
        CssProperty::ContainerName(value) => value.as_deref().unwrap_or("none").to_string(),
        CssProperty::PointerEvents(value) => fmt_pointer_events(*value).to_string(),
        CssProperty::Appearance(Appearance::Auto) => "auto".to_string(),
        CssProperty::Appearance(Appearance::None) => "none".to_string(),
        CssProperty::Appearance(Appearance::BaseSelect) => "base-select".to_string(),
        CssProperty::Appearance(Appearance::Base) => "base".to_string(),
        CssProperty::UserSelect(value) => fmt_user_select(*value).to_string(),
        CssProperty::Cursor(value) => fmt_cursor(value),
        CssProperty::TouchAction(value) => fmt_touch_action(*value).to_string(),
        _ => return None,
    };
    Some(out)
}

fn fmt_motion_and_cue_property(property: &CssProperty) -> String {
    match property {
        CssProperty::TransitionProperty(targets) => fmt_transition_property(targets),
        CssProperty::TransitionDuration(secs)
        | CssProperty::TransitionDelay(secs)
        | CssProperty::AnimationDuration(secs)
        | CssProperty::AnimationDelay(secs) => fmt_seconds_list(secs),
        CssProperty::TransitionTimingFunction(list) | CssProperty::AnimationTimingFunction(list) => list
            .iter()
            .map(|tf| fmt_timing_function(*tf))
            .collect::<Vec<_>>()
            .join(", "),
        CssProperty::AnimationName(names) => fmt_animation_names(names),
        CssProperty::AnimationIterationCount(counts) => fmt_iteration_counts(counts),
        CssProperty::AnimationDirection(dirs) => fmt_playback_directions(dirs),
        CssProperty::AnimationFillMode(modes) => fmt_fill_modes(modes),
        CssProperty::AnimationPlayState(states) => fmt_play_states(states),
        _ => unreachable!("non-motion property reached fmt_motion_and_cue_property"),
    }
}

fn fmt_corner_radius(value: CornerRadius) -> String {
    if value.x == value.y {
        fmt_len(value.x)
    } else {
        format!("{} {}", fmt_len(value.x), fmt_len(value.y))
    }
}

fn fmt_grid_edge(edge: &GridEdge) -> String {
    match edge {
        GridEdge::Auto => "auto".to_string(),
        GridEdge::Line(line) => line.to_string(),
        GridEdge::Span(span) => format!("span {span}"),
        GridEdge::Named(name) => name.clone(),
        GridEdge::NamedLine { index, name } => format!("{index} {name}"),
        GridEdge::NamedSpan { count, name } => format!("span {count} {name}"),
    }
}

fn fmt_grid_template_areas(areas: &GridTemplateAreas) -> String {
    if areas.0.is_empty() {
        return "none".to_string();
    }
    areas
        .0
        .iter()
        .map(|row| {
            let line = row
                .iter()
                .map(|cell| cell.as_deref().unwrap_or("."))
                .collect::<Vec<_>>()
                .join(" ");
            fmt_quoted_string(&line)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn fmt_grid_auto_flow(flow: GridAutoFlow) -> &'static str {
    match flow {
        GridAutoFlow::Row => "row",
        GridAutoFlow::Column => "column",
        GridAutoFlow::RowDense => "row dense",
        GridAutoFlow::ColumnDense => "column dense",
    }
}

fn fmt_line_height(value: LineHeight) -> String {
    match value {
        LineHeight::Normal => "normal".to_string(),
        LineHeight::Number(n) => fmt_num(n),
        LineHeight::Px(px) => format!("{}px", fmt_num(px)),
        LineHeight::Percent(pct) => format!("{}%", fmt_num(pct)),
    }
}

fn fmt_text_spacing(value: TextSpacing) -> String {
    match value {
        TextSpacing::Normal => "normal".to_string(),
        TextSpacing::Px(px) => format!("{}px", fmt_num(px)),
    }
}

fn fmt_text_align_spec(value: TextAlignSpec) -> &'static str {
    match value {
        TextAlignSpec::Start => "start",
        TextAlignSpec::End => "end",
        TextAlignSpec::Left => "left",
        TextAlignSpec::Center => "center",
        TextAlignSpec::Right => "right",
        TextAlignSpec::Justify => "justify",
    }
}

fn fmt_unicode_bidi(value: UnicodeBidi) -> &'static str {
    match value {
        UnicodeBidi::Normal => "normal",
        UnicodeBidi::Embed => "embed",
        UnicodeBidi::Isolate => "isolate",
        UnicodeBidi::BidiOverride => "bidi-override",
        UnicodeBidi::IsolateOverride => "isolate-override",
        UnicodeBidi::Plaintext => "plaintext",
    }
}

fn fmt_white_space(value: WhiteSpace) -> &'static str {
    match value {
        WhiteSpace::Normal => "normal",
        WhiteSpace::Nowrap => "nowrap",
        WhiteSpace::Pre => "pre",
        WhiteSpace::PreWrap => "pre-wrap",
        WhiteSpace::PreLine => "pre-line",
        WhiteSpace::BreakSpaces => "break-spaces",
    }
}

fn fmt_text_decoration_style(value: TextDecorationStyle) -> &'static str {
    match value {
        TextDecorationStyle::Solid => "solid",
        TextDecorationStyle::Double => "double",
        TextDecorationStyle::Dotted => "dotted",
        TextDecorationStyle::Dashed => "dashed",
        TextDecorationStyle::Wavy => "wavy",
    }
}

fn fmt_text_transform(value: TextTransform) -> &'static str {
    match value {
        TextTransform::None => "none",
        TextTransform::Uppercase => "uppercase",
        TextTransform::Lowercase => "lowercase",
        TextTransform::Capitalize => "capitalize",
    }
}

fn fmt_text_shadow(shadow: TextShadow) -> String {
    match shadow {
        TextShadow::None => "none".to_string(),
        TextShadow::Offset { x, y, blur, color } => {
            format!(
                "{}px {}px {}px {}",
                fmt_num(x),
                fmt_num(y),
                fmt_num(blur),
                fmt_color_or_current(color)
            )
        }
    }
}

fn fmt_text_rendering(rendering: TextRendering) -> &'static str {
    match rendering {
        TextRendering::Auto => "auto",
        TextRendering::OptimizeSpeed => "optimizeSpeed",
        TextRendering::OptimizeLegibility => "optimizeLegibility",
        TextRendering::GeometricPrecision => "geometricPrecision",
    }
}

fn fmt_object_fit(fit: UIObjectFit) -> &'static str {
    match fit {
        UIObjectFit::Fill => "fill",
        UIObjectFit::Contain => "contain",
        UIObjectFit::Cover => "cover",
        UIObjectFit::None => "none",
        UIObjectFit::ScaleDown => "scale-down",
    }
}

fn fmt_border_image_source(src: &str) -> String {
    if src.is_empty() {
        "none".to_string()
    } else {
        format!("url({})", fmt_quoted_string(src))
    }
}

fn fmt_outline_style(style: OutlineStyle) -> &'static str {
    match style {
        OutlineStyle::None => "none",
        OutlineStyle::Solid => "solid",
        OutlineStyle::Dotted => "dotted",
        OutlineStyle::Dashed => "dashed",
    }
}

fn fmt_blend_mode(mode: UIBlendMode) -> &'static str {
    match mode {
        UIBlendMode::Normal => "normal",
        UIBlendMode::Multiply => "multiply",
        UIBlendMode::Screen => "screen",
        UIBlendMode::Overlay => "overlay",
        UIBlendMode::Darken => "darken",
        UIBlendMode::Lighten => "lighten",
        UIBlendMode::ColorDodge => "color-dodge",
        UIBlendMode::ColorBurn => "color-burn",
        UIBlendMode::HardLight => "hard-light",
        UIBlendMode::SoftLight => "soft-light",
        UIBlendMode::Difference => "difference",
        UIBlendMode::Exclusion => "exclusion",
        UIBlendMode::Hue => "hue",
        UIBlendMode::Saturation => "saturation",
        UIBlendMode::Color => "color",
        UIBlendMode::Luminosity => "luminosity",
        UIBlendMode::PlusLighter => "plus-lighter",
    }
}

fn fmt_overflow(value: Overflow) -> &'static str {
    match value {
        Overflow::Visible => "visible",
        Overflow::Hidden => "hidden",
        Overflow::Clip => "clip",
        Overflow::Scroll => "scroll",
        Overflow::Auto => "auto",
    }
}

fn fmt_pointer_events(value: PointerEvents) -> &'static str {
    match value {
        PointerEvents::Auto => "auto",
        PointerEvents::None => "none",
    }
}

fn fmt_user_select(value: UserSelect) -> &'static str {
    match value {
        UserSelect::Auto => "auto",
        UserSelect::None => "none",
        UserSelect::Text => "text",
        UserSelect::All => "all",
    }
}

fn fmt_transition_property(targets: &[crate::transition::TransitionTarget]) -> String {
    if targets.is_empty() {
        return "none".to_string();
    }
    targets
        .iter()
        .map(|target| match target {
            crate::transition::TransitionTarget::All => "all".to_string(),
            crate::transition::TransitionTarget::Longhands(ids) => fmt_transition_longhands(ids),
            crate::transition::TransitionTarget::MaterialProperty(name) => format!("-acacia-material-{name}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_seconds_list(secs: &[f32]) -> String {
    if secs.is_empty() {
        return "0s".to_string();
    }
    secs.iter()
        .map(|s| format!("{}s", fmt_num(*s)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_animation_names(names: &[Option<String>]) -> String {
    if names.is_empty() {
        return "none".to_string();
    }
    names
        .iter()
        .map(|name| name.as_deref().unwrap_or("none"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_iteration_counts(counts: &[IterationCount]) -> String {
    counts
        .iter()
        .map(|count| match count {
            IterationCount::Finite(n) => fmt_num(*n),
            IterationCount::Infinite => "infinite".to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_playback_directions(dirs: &[PlaybackDirection]) -> String {
    dirs.iter()
        .map(|dir| match dir {
            PlaybackDirection::Normal => "normal",
            PlaybackDirection::Reverse => "reverse",
            PlaybackDirection::Alternate => "alternate",
            PlaybackDirection::AlternateReverse => "alternate-reverse",
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_fill_modes(modes: &[FillMode]) -> String {
    modes
        .iter()
        .map(|mode| match mode {
            FillMode::None => "none",
            FillMode::Forwards => "forwards",
            FillMode::Backwards => "backwards",
            FillMode::Both => "both",
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_play_states(states: &[PlayState]) -> String {
    states
        .iter()
        .map(|state| match state {
            PlayState::Running => "running",
            PlayState::Paused => "paused",
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn fmt_num(value: f32) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    let rounded = value.round();
    if (value - rounded).abs() == 0.0 && rounded.abs() < 1.0e9 {
        return format!("{}", rounded as i64);
    }
    format!("{value}")
}

pub(super) fn fmt_len(value: LengthPercentage) -> String {
    match value {
        LengthPercentage::Px(px) => format!("{}px", fmt_num(px)),
        LengthPercentage::Percent(pct) => format!("{}%", fmt_num(pct)),
        LengthPercentage::Calc(id) => id.format_css(),
    }
}

pub(super) fn fmt_len_auto(value: LengthPercentageAuto) -> String {
    match value {
        LengthPercentageAuto::Px(px) => format!("{}px", fmt_num(px)),
        LengthPercentageAuto::Percent(pct) => format!("{}%", fmt_num(pct)),
        LengthPercentageAuto::Calc(id) => id.format_css(),
        LengthPercentageAuto::Auto => "auto".to_string(),
        LengthPercentageAuto::None => "none".to_string(),
        LengthPercentageAuto::MinContent => "min-content".to_string(),
        LengthPercentageAuto::MaxContent => "max-content".to_string(),
        LengthPercentageAuto::FitContent => "fit-content".to_string(),
        LengthPercentageAuto::Content => "content".to_string(),
        LengthPercentageAuto::Stretch => "stretch".to_string(),
    }
}

pub(super) fn fmt_color(color: Color) -> String {
    if color.a == 0.0 && color.r == 0.0 && color.g == 0.0 && color.b == 0.0 {
        return "transparent".to_string();
    }
    let to_u8 = |c: f32| -> Option<u8> {
        let clamped = c.clamp(0.0, 1.0);
        let q = (clamped * 255.0).round() as u8;
        ((f32::from(q) / 255.0 - c).abs() < 1e-4).then_some(q)
    };
    if let (Some(r), Some(g), Some(b), Some(a)) = (to_u8(color.r), to_u8(color.g), to_u8(color.b), to_u8(color.a)) {
        if a == 255 {
            return format!("#{r:02x}{g:02x}{b:02x}");
        }
        return format!("#{r:02x}{g:02x}{b:02x}{a:02x}");
    }
    let r = fmt_num(color.r * 255.0);
    let g = fmt_num(color.g * 255.0);
    let b = fmt_num(color.b * 255.0);
    if (color.a - 1.0).abs() < 1e-4 {
        format!("rgb({r}, {g}, {b})")
    } else {
        format!("rgba({r}, {g}, {b}, {})", fmt_num(color.a))
    }
}

pub(super) fn fmt_color_or_current(color: ColorOrCurrent) -> String {
    match color {
        ColorOrCurrent::CurrentColor => "currentcolor".to_string(),
        ColorOrCurrent::Color(c) => fmt_color(c),
    }
}

pub(super) fn fmt_svg_paint(paint: SvgPaint) -> String {
    match paint {
        SvgPaint::None => "none".to_string(),
        SvgPaint::CurrentColor => "currentcolor".to_string(),
        SvgPaint::Color(c) => fmt_color(c),
    }
}

pub(super) fn fmt_quoted_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

pub(super) fn fmt_timing_function(tf: Ease) -> String {
    match tf {
        Ease::Linear => "linear".to_string(),
        tf if tf == Ease::CSS_EASE => "ease".to_string(),
        tf if tf == Ease::EASE_IN => "ease-in".to_string(),
        tf if tf == Ease::EASE_OUT => "ease-out".to_string(),
        tf if tf == Ease::EASE_IN_OUT => "ease-in-out".to_string(),
        Ease::CubicBezier { x1, y1, x2, y2 } => format!(
            "cubic-bezier({}, {}, {}, {})",
            fmt_num(x1),
            fmt_num(y1),
            fmt_num(x2),
            fmt_num(y2)
        ),
        Ease::Steps { count, position } => {
            let pos = match position {
                StepPosition::JumpStart => "jump-start",
                StepPosition::JumpEnd => "jump-end",
                StepPosition::JumpNone => "jump-none",
                StepPosition::JumpBoth => "jump-both",
            };
            format!("steps({count}, {pos})")
        }
        _ => "ease".to_string(),
    }
}

fn fmt_transition_longhands(ids: &[acacia_ui_api::UIPropertyId]) -> String {
    if ids.len() == 1
        && let Some(desc) = descriptor(ids[0])
    {
        return desc.name().to_string();
    }
    if let Some(shorthand) = crate::property::registry::shorthand_css_names()
        .find(|name| crate::property::registry::shorthand_longhands(name).as_slice() == ids)
    {
        return shorthand.to_string();
    }
    ids.iter()
        .filter_map(|id| descriptor(*id).map(|desc| desc.name()))
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_font_family(value: &str) -> String {
    if value.trim().is_empty() {
        return "sans-serif".to_string();
    }
    value
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let is_generic = matches!(
                part.to_ascii_lowercase().as_str(),
                "serif" | "sans-serif" | "monospace" | "cursive" | "fantasy" | "system-ui"
            );
            if is_generic {
                part.to_ascii_lowercase()
            } else {
                fmt_quoted_string(part)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_display(v: Display) -> &'static str {
    match v {
        Display::Flex => "flex",
        Display::Grid => "grid",
        Display::Block => "block",
        Display::Inline => "inline",
        Display::InlineBlock => "inline-block",
        Display::InlineFlex => "inline-flex",
        Display::InlineGrid => "inline-grid",
        Display::FlowRoot => "flow-root",
        Display::Contents => "contents",
        Display::ListItem => "list-item",
        Display::Table => "table",
        Display::InlineTable => "inline-table",
        Display::TableHeaderGroup => "table-header-group",
        Display::TableRowGroup => "table-row-group",
        Display::TableFooterGroup => "table-footer-group",
        Display::TableRow => "table-row",
        Display::TableCell => "table-cell",
        Display::TableCaption => "table-caption",
        Display::TableColumn => "table-column",
        Display::TableColumnGroup => "table-column-group",
        Display::None => "none",
    }
}

fn fmt_flex_direction(v: FlexDirection) -> &'static str {
    match v {
        FlexDirection::Row => "row",
        FlexDirection::Column => "column",
        FlexDirection::RowReverse => "row-reverse",
        FlexDirection::ColumnReverse => "column-reverse",
    }
}

fn fmt_justify_content(v: JustifyContent) -> &'static str {
    match v {
        JustifyContent::FlexStart => "flex-start",
        JustifyContent::FlexEnd => "flex-end",
        JustifyContent::Center => "center",
        JustifyContent::SpaceBetween => "space-between",
        JustifyContent::SpaceAround => "space-around",
        JustifyContent::SpaceEvenly => "space-evenly",
        JustifyContent::Normal => "normal",
        JustifyContent::Start => "start",
        JustifyContent::End => "end",
        JustifyContent::Stretch => "stretch",
        JustifyContent::Left => "left",
        JustifyContent::Right => "right",
        JustifyContent::SafeFlexStart => "safe flex-start",
        JustifyContent::SafeFlexEnd => "safe flex-end",
        JustifyContent::SafeCenter => "safe center",
        JustifyContent::SafeStart => "safe start",
        JustifyContent::SafeEnd => "safe end",
        JustifyContent::SafeLeft => "safe left",
        JustifyContent::SafeRight => "safe right",
        JustifyContent::UnsafeFlexStart => "unsafe flex-start",
        JustifyContent::UnsafeFlexEnd => "unsafe flex-end",
        JustifyContent::UnsafeCenter => "unsafe center",
        JustifyContent::UnsafeStart => "unsafe start",
        JustifyContent::UnsafeEnd => "unsafe end",
        JustifyContent::UnsafeLeft => "unsafe left",
        JustifyContent::UnsafeRight => "unsafe right",
    }
}

fn fmt_align_items(v: AlignItems) -> &'static str {
    match v {
        AlignItems::FlexStart => "flex-start",
        AlignItems::FlexEnd => "flex-end",
        AlignItems::Center => "center",
        AlignItems::Stretch => "stretch",
        AlignItems::Baseline => "baseline",
        AlignItems::Normal => "normal",
        AlignItems::Start => "start",
        AlignItems::End => "end",
        AlignItems::SelfStart => "self-start",
        AlignItems::SelfEnd => "self-end",
        AlignItems::Left => "left",
        AlignItems::Right => "right",
        AlignItems::FirstBaseline => "first baseline",
        AlignItems::LastBaseline => "last baseline",
        AlignItems::SafeFlexStart => "safe flex-start",
        AlignItems::SafeFlexEnd => "safe flex-end",
        AlignItems::SafeCenter => "safe center",
        AlignItems::SafeStart => "safe start",
        AlignItems::SafeEnd => "safe end",
        AlignItems::SafeSelfStart => "safe self-start",
        AlignItems::SafeSelfEnd => "safe self-end",
        AlignItems::SafeLeft => "safe left",
        AlignItems::SafeRight => "safe right",
        AlignItems::UnsafeFlexStart => "unsafe flex-start",
        AlignItems::UnsafeFlexEnd => "unsafe flex-end",
        AlignItems::UnsafeCenter => "unsafe center",
        AlignItems::UnsafeStart => "unsafe start",
        AlignItems::UnsafeEnd => "unsafe end",
        AlignItems::UnsafeSelfStart => "unsafe self-start",
        AlignItems::UnsafeSelfEnd => "unsafe self-end",
        AlignItems::UnsafeLeft => "unsafe left",
        AlignItems::UnsafeRight => "unsafe right",
    }
}

fn fmt_flex_wrap(v: FlexWrap) -> &'static str {
    match v {
        FlexWrap::NoWrap => "nowrap",
        FlexWrap::Wrap => "wrap",
        FlexWrap::WrapReverse => "wrap-reverse",
    }
}

fn fmt_align_content(v: AlignContent) -> &'static str {
    match v {
        AlignContent::FlexStart => "flex-start",
        AlignContent::FlexEnd => "flex-end",
        AlignContent::Center => "center",
        AlignContent::SpaceBetween => "space-between",
        AlignContent::SpaceAround => "space-around",
        AlignContent::SpaceEvenly => "space-evenly",
        AlignContent::Stretch => "stretch",
        AlignContent::Normal => "normal",
        AlignContent::Start => "start",
        AlignContent::End => "end",
        AlignContent::SafeFlexStart => "safe flex-start",
        AlignContent::SafeFlexEnd => "safe flex-end",
        AlignContent::SafeCenter => "safe center",
        AlignContent::SafeStart => "safe start",
        AlignContent::SafeEnd => "safe end",
        AlignContent::UnsafeFlexStart => "unsafe flex-start",
        AlignContent::UnsafeFlexEnd => "unsafe flex-end",
        AlignContent::UnsafeCenter => "unsafe center",
        AlignContent::UnsafeStart => "unsafe start",
        AlignContent::UnsafeEnd => "unsafe end",
    }
}

fn fmt_auto_color(v: AutoColor) -> String {
    match v {
        AutoColor::Auto => "auto".to_string(),
        AutoColor::Color(c) => fmt_color(c),
    }
}

fn fmt_text_decoration_line(v: TextDecorationLine) -> String {
    if v.is_none() {
        return "none".to_string();
    }
    let mut parts = Vec::with_capacity(3);
    if v.underline {
        parts.push("underline");
    }
    if v.overline {
        parts.push("overline");
    }
    if v.line_through {
        parts.push("line-through");
    }
    parts.join(" ")
}

fn fmt_cursor(cursor: &Cursor) -> String {
    match cursor.keyword() {
        Some(keyword) => keyword.to_string(),
        None => match cursor {
            Cursor::Image(image) => {
                let mut out = format!("url({})", fmt_quoted_string(&image.url));
                if let Some([x, y]) = image.hotspot {
                    out.push_str(&format!(" {} {}", fmt_num(x), fmt_num(y)));
                }
                out.push_str(&format!(", {}", fmt_cursor(&image.fallback)));
                out
            }
            _ => "auto".to_string(),
        },
    }
}

fn fmt_touch_action(v: TouchAction) -> &'static str {
    match v {
        TouchAction::Auto => "auto",
        TouchAction::None => "none",
        TouchAction::Manipulation => "manipulation",
        TouchAction::PanX => "pan-x",
        TouchAction::PanY => "pan-y",
        TouchAction::PinchZoom => "pinch-zoom",
        TouchAction::PanXPanY => "pan-x pan-y",
        TouchAction::PanXPinchZoom => "pan-x pinch-zoom",
        TouchAction::PanYPinchZoom => "pan-y pinch-zoom",
        TouchAction::PanXPanYPinchZoom => "pan-x pan-y pinch-zoom",
    }
}
