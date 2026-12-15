//! One parsed CSS declaration.
//!
//! [`CssProperty`] is the canonical typed form of a declaration's value: what
//! a grammar produces, what the cascade stores, and what a registry row writes
//! onto a [`crate::computed::ComputedStyle`]. One variant per longhand, named
//! after it, so a declaration can never name a property the registry lacks.
//!
//! Every variant holds exactly one payload. That is what lets the registry
//! write a declaration as its property identifier followed by that payload,
//! so the bytes of a stored declaration never depend on where its variant
//! sits in this list.

use acacia_core::Color;
use acacia_curve::Ease;
use acacia_ui_api::{UIBlendMode, UIFillRule, UIImageSampler, UIObjectFit};

use super::*;
use crate::dimension::Angle;
use crate::transform::{BackfaceVisibility, Perspective, Scale, TransformList, TransformOrigin, Translate};
use crate::transition::TransitionTarget;

#[derive(Debug, Clone, PartialEq)]
pub enum CssProperty {
    Display(Display),
    FlexDirection(FlexDirection),
    JustifyContent(JustifyContent),
    JustifyItems(AlignItems),
    JustifySelf(Option<AlignItems>),
    AlignItems(AlignItems),
    AlignSelf(Option<AlignItems>),
    FlexGrow(f32),
    FlexShrink(f32),
    FlexBasis(LengthPercentageAuto),
    FlexWrap(FlexWrap),
    AlignContent(AlignContent),
    Float(Float),
    Clear(Clear),
    VerticalAlign(VerticalAlign),
    BoxDecorationBreak(BoxDecorationBreak),
    Isolation(Isolation),
    RowGap(LengthPercentage),
    ColumnGap(LengthPercentage),
    /// `order`: where a flex or grid item sits in the visual order its
    /// container lays out, paints and hit-tests in. The document keeps the
    /// order the item was authored in.
    Order(i32),

    Width(LengthPercentageAuto),
    Height(LengthPercentageAuto),
    MinWidth(LengthPercentageAuto),
    MaxWidth(LengthPercentageAuto),
    MinHeight(LengthPercentageAuto),
    MaxHeight(LengthPercentageAuto),
    BoxSizing(BoxSizing),
    ContainIntrinsicBlockSize(ContainIntrinsicBlockSize),
    /// `aspect-ratio`. `None` is `auto`: the box takes no ratio of its own.
    /// A value is the finite, positive width-to-height ratio a `<ratio>`
    /// reduces to, so `16 / 9` and `1.7778` are one computed value.
    AspectRatio(Option<f32>),

    MarginTop(LengthPercentageAuto),
    MarginRight(LengthPercentageAuto),
    MarginBottom(LengthPercentageAuto),
    MarginLeft(LengthPercentageAuto),

    PaddingTop(LengthPercentage),
    PaddingRight(LengthPercentage),
    PaddingBottom(LengthPercentage),
    PaddingLeft(LengthPercentage),

    BorderTopWidth(LengthPercentage),
    BorderRightWidth(LengthPercentage),
    BorderBottomWidth(LengthPercentage),
    BorderLeftWidth(LengthPercentage),
    BorderTopStyle(BorderStyle),
    BorderRightStyle(BorderStyle),
    BorderBottomStyle(BorderStyle),
    BorderLeftStyle(BorderStyle),

    Color(Color),
    AccentColor(AutoColor),
    BackgroundColor(Color),

    BorderTopColor(ColorOrCurrent),
    BorderRightColor(ColorOrCurrent),
    BorderBottomColor(ColorOrCurrent),
    BorderLeftColor(ColorOrCurrent),

    BorderTopLeftRadius(CornerRadius),
    BorderTopRightRadius(CornerRadius),
    BorderBottomRightRadius(CornerRadius),
    BorderBottomLeftRadius(CornerRadius),

    Opacity(f32),

    FontFamily(String),
    FontSize(LengthPercentage),
    FontWeight(u16),
    LineHeight(LineHeight),
    LetterSpacing(TextSpacing),
    WordSpacing(TextSpacing),

    TextAlign(TextAlignSpec),
    WhiteSpace(WhiteSpace),
    OverflowWrap(OverflowWrap),
    WordBreak(WordBreak),
    TextOverflow(TextOverflow),
    TextDecorationLine(TextDecorationLine),
    TextDecorationColor(ColorOrCurrent),
    TextDecorationThickness(TextDecorationThickness),
    TextDecorationStyle(TextDecorationStyle),
    TextIndent(LengthPercentage),
    TextUnderlineOffset(LengthPercentageAuto),
    TextDecorationSkipInk(TextDecorationSkipInk),
    ListStyleType(ListStyleType),
    ListStylePosition(ListStylePosition),
    Direction(Direction),
    TextTransform(TextTransform),
    FontStyle(FontStyle),
    /// `overflow-x` and `overflow-y`: what the box does with the content that
    /// overflows it along each axis. The pair is read together, so an axis
    /// written `visible` beside a contained one scrolls instead of spilling.
    OverflowX(Overflow),
    OverflowY(Overflow),
    /// `overscroll-behavior-x` and `overscroll-behavior-y`: what a scroll does
    /// once the box has no more room along each axis. Read only where a scroll
    /// is routed, and only on a box that scrolls at all.
    OverscrollBehaviorX(Overscroll),
    OverscrollBehaviorY(Overscroll),
    AcaciaScrollbarStep(ScrollbarLength),
    AcaciaScrollbarTrackPress(ScrollbarTrackPress),
    AcaciaScrollbarGlyphRadius(ScrollbarLength),
    ScrollbarWidth(ScrollbarWidth),
    ScrollbarColor(ScrollbarColors),
    ScrollbarGutter(ScrollbarGutter),
    ScrollBehavior(ScrollBehavior),
    ScrollSnapType(ScrollSnapType),
    ScrollSnapAlign(ScrollSnapAlign),
    OverflowAnchor(OverflowAnchor),
    /// `anchor-name`: anchor names exposed by this element.
    AnchorName(AnchorName),
    /// `position-anchor`: anchor name an element positions against.
    PositionAnchor(PositionAnchor),
    /// `position-area`: region of the anchor grid a positioned element occupies.
    PositionArea(PositionArea),
    /// `position-try-fallbacks`: axis-flip fallbacks when the preferred area overflows.
    PositionTryFallbacks(PositionTryFallbacks),
    /// `interest-delay-start`: delay before interest shows on an invoker.
    InterestDelayStart(InterestDelay),
    /// `interest-delay-end`: delay before interest hides on an invoker.
    InterestDelayEnd(InterestDelay),
    /// `nav-up`: `#id` selector focused on directional Up navigation.
    NavUp(NavTarget),
    /// `nav-right`: `#id` selector focused on directional Right navigation.
    NavRight(NavTarget),
    /// `nav-down`: `#id` selector focused on directional Down navigation.
    NavDown(NavTarget),
    /// `nav-left`: `#id` selector focused on directional Left navigation.
    NavLeft(NavTarget),
    /// `container-type`: what a `@container` rule may ask this box about.
    ContainerType(ContainerType),
    /// `container-name`: the name a `@container` rule may call this box by.
    /// `None` is `none`, which leaves the box answering only to the queries
    /// that name no container at all.
    ContainerName(Option<String>),
    PointerEvents(PointerEvents),
    Appearance(Appearance),
    UserSelect(UserSelect),
    Visibility(Visibility),
    Cursor(Cursor),
    TouchAction(TouchAction),

    GridTemplateColumns(Vec<TrackComponent>),
    GridTemplateRows(Vec<TrackComponent>),
    GridRowStart(GridEdge),
    GridRowEnd(GridEdge),
    GridColumnStart(GridEdge),
    GridColumnEnd(GridEdge),
    GridTemplateAreas(GridTemplateAreas),
    /// `grid-auto-columns` / `grid-auto-rows`: the sizing functions the tracks
    /// a grid creates outside its template take, cycled once the list runs out.
    /// `auto` is that list with one entry rather than a keyword, so every value
    /// this property holds has the same shape.
    GridAutoColumns(Vec<TrackSize>),
    GridAutoRows(Vec<TrackSize>),
    GridAutoFlow(GridAutoFlow),

    Position(Position),
    ZIndex(ZIndex),
    Top(LengthPercentageAuto),
    Right(LengthPercentageAuto),
    Bottom(LengthPercentageAuto),
    Left(LengthPercentageAuto),

    /// `transition-property`: what each declared transition moves. Empty is
    /// `none`; the initial value is the one-entry list `all`.
    TransitionProperty(Vec<TransitionTarget>),
    /// `transition-duration`, `transition-delay`: seconds, one per declared
    /// transition, cycled once the list runs out.
    TransitionDuration(Vec<f32>),
    TransitionDelay(Vec<f32>),
    /// `transition-timing-function`: how each declared transition is paced,
    /// cycled the same way.
    TransitionTimingFunction(Vec<Ease>),

    /// `animation-name`: the `@keyframes` rule each declared animation runs.
    /// `None` is the `none` keyword, which holds the entry's place in the eight
    /// lists without running anything. This is the list that says how many
    /// animations an element declares.
    AnimationName(Vec<Option<String>>),
    /// `animation-duration`, `animation-delay`: seconds, one per declared
    /// animation, cycled once the list runs out.
    AnimationDuration(Vec<f32>),
    AnimationDelay(Vec<f32>),
    /// `animation-iteration-count`, `animation-direction`,
    /// `animation-fill-mode`, `animation-play-state`: how many runs each
    /// animation has, which way round they play, what it writes outside them,
    /// and whether its clock is moving. All cycled the same way.
    AnimationIterationCount(Vec<IterationCount>),
    AnimationDirection(Vec<PlaybackDirection>),
    AnimationFillMode(Vec<FillMode>),
    AnimationPlayState(Vec<PlayState>),
    /// `animation-timing-function`: the pacing each animation gives a key that
    /// states none of its own.
    AnimationTimingFunction(Vec<Ease>),
    BackgroundImage(Vec<BackgroundImage>),
    BackgroundSize(Vec<BackgroundSize>),
    BackgroundPosition(Vec<BackgroundPosition>),
    BackgroundRepeat(Vec<BackgroundRepeat>),
    /// `background-origin`: per-layer positioning boxes for background images.
    BackgroundOrigin(Vec<BackgroundBox>),
    /// `background-clip`: which of the element's three boxes each background
    /// layer (and the bottom layer's background colour) is painted inside.
    BackgroundClip(Vec<BackgroundBox>),
    /// `object-fit`: how a replaced element's image is sized inside the box
    /// layout gave it.
    ObjectFit(UIObjectFit),
    /// `object-position`: where that sized image sits in the box, in the same
    /// two-axis syntax `background-position` uses.
    ObjectPosition(BackgroundPosition),
    /// `image-rendering`: how every image this element paints is filtered.
    ImageRendering(UIImageSampler),
    BoxShadow(Vec<BoxShadow>),

    /// `content`: what a derived box holds, and so whether there is one at
    /// all. An authored `attr(name)` reaches the cascade as
    /// [`GeneratedContent::Attr`] and is read against the owner as the style
    /// is stored.
    Content(GeneratedContent),

    /// `transform`: the operations this box's whole subtree is mapped by.
    /// They never move the box in the layout tree; the subtree is mapped after
    /// it has been laid out where its ancestors put it.
    Transform(TransformList),
    /// `transform-origin`: the point every one of this box's transforms
    /// happens about, as a fraction of the box's own border box.
    TransformOrigin(TransformOrigin),
    /// `translate`, `scale` and `rotate`: the same three operations
    /// [`CssProperty::Transform`] writes as a list, each as a property of its
    /// own so a rule can set one without restating the others. They compose
    /// ahead of the list, in this order.
    Translate(Translate),
    Scale(Scale),
    Rotate(Angle),
    /// `perspective`: how far in front of this box the eye its children are
    /// seen from stands.
    Perspective(Perspective),
    /// `perspective-origin`: where over this box that eye stands, as a
    /// fraction of the box's own border box.
    PerspectiveOrigin(TransformOrigin),
    /// `backface-visibility`: whether this box is drawn, and hit, while it is
    /// turned away from the viewer.
    BackfaceVisibility(BackfaceVisibility),
    HitTestAlpha(f32),

    BorderImageSource(String),
    /// Sides plus the `fill` keyword.
    BorderImageSlice((Sides<BorderImageSliceValue>, bool)),
    BorderImageWidth(Sides<BorderImageWidthValue>),
    BorderImageRepeat(BorderImageRepeat),

    /// `outline-width`: how thick the outline is drawn, in pixels.
    OutlineWidth(f32),
    /// `outline-color`: what colour it is drawn in.
    OutlineColor(ColorOrCurrent),
    /// `outline-style`: how it is drawn, and whether it is drawn at all.
    OutlineStyle(OutlineStyle),
    /// `outline-offset`: how far outside the border box it sits, in pixels.
    OutlineOffset(f32),

    /// `clip-path`: the shape the box and its descendants are cut to.
    ClipPath(ClipPath),

    /// `mask-image`: the image whose channel says how much of the box and its
    /// descendants survives, written exactly as a
    /// [`CssProperty::BackgroundImage`] is.
    MaskImage(BackgroundImage),
    /// `mask-mode`: which channel of that image is read.
    MaskMode(MaskMode),
    MaskOrigin(BackgroundBox),
    MaskClip(MaskClip),
    MaskSize(BackgroundSize),
    MaskPosition(BackgroundPosition),
    MaskRepeat(BackgroundRepeat),

    /// `fill`: the colour that paints the inside of a drawn path.
    Fill(SvgPaint),
    /// `fill-rule`: how a drawn path decides which points it encloses.
    FillRule(UIFillRule),
    /// `stroke`: the colour that paints the outline of a drawn path.
    Stroke(SvgPaint),

    /// `filter`: what the box's drawn subtree is passed through, in the order
    /// the operations were written.
    Filter(FilterList),
    BackdropFilter(FilterList),

    /// `mix-blend-mode`: how the box's drawn subtree is laid onto what lies
    /// beneath it.
    MixBlendMode(UIBlendMode),
    /// `material`: optional custom UI material asset reference.
    Material(MaterialSource),
    /// `stroke-linecap`: how open endpoints of a stroked path are capped.
    StrokeLinecap(StrokeLinecap),
    /// `stroke-linejoin`: how corners of a stroked path are joined.
    StrokeLinejoin(StrokeLinejoin),

    /// `-webkit-text-stroke-width`: how wide a stroke is drawn along each glyph's
    /// outline, in pixels. Zero draws none.
    TextStrokeWidth(f32),
    /// `-webkit-text-stroke-color`: what colour that stroke is drawn in.
    TextStrokeColor(ColorOrCurrent),
    /// `-webkit-text-fill-color`: what colour each glyph's fill is drawn in,
    /// separate from `color`.
    TextFillColor(ColorOrCurrent),
    /// `text-shadow`: a shadow of the glyphs, offset, blurred and in one colour.
    TextShadow(TextShadow),
    /// `text-fit`: how a text's font size adjusts to fit its box width.
    TextFit(TextFit),
    /// `text-rendering`: geometric precision vs pixel-grid bitmap rendering hint.
    TextRendering(TextRendering),

    /// Declarative audio cues triggered by unified UI interaction and lifecycle events.
    AudioCueHoverStart(AudioCue),
    AudioCueHoverEnd(AudioCue),
    AudioCuePressStart(AudioCue),
    AudioCuePressEnd(AudioCue),
    AudioCuePressCancel(AudioCue),
    AudioCueClick(AudioCue),
    AudioCueFocusStart(AudioCue),
    AudioCueFocusEnd(AudioCue),
    AudioCueSubmit(AudioCue),
    AudioCueSubmitCancel(AudioCue),
    AudioCueChange(AudioCue),
    AudioCueCommand(AudioCue),
    AudioCuePopupStart(AudioCue),
    AudioCuePopupEnd(AudioCue),
    AudioCueDragStart(AudioCue),
    AudioCueDragEnd(AudioCue),
    AudioCueDragCancel(AudioCue),
    AudioCueDragOverStart(AudioCue),
    AudioCueDragOverEnd(AudioCue),
    AudioCueDragOverCancel(AudioCue),
    AudioCueScrollEnd(AudioCue),
    AudioCueMountStart(AudioCue),
    AudioCueTransitionStart(AudioCue),
    AudioCueTransitionEnd(AudioCue),
    AudioCueTransitionCancel(AudioCue),
    AudioCueAnimationStart(AudioCue),
    AudioCueAnimationEnd(AudioCue),
    AudioCueAnimationCancel(AudioCue),
    /// `-acacia-audio-cue-volume`: inherited gain multiplier applied to audio cues on this element.
    AudioCueVolume(f32),
    /// `unicode-bidi`: bidirectional embedding/isolation algorithm control.
    UnicodeBidi(UnicodeBidi),
    /// `scroll-snap-stop`: whether a directional scroll may pass over a snap position.
    ScrollSnapStop(ScrollSnapStop),
    /// `scroll-padding-*`: optimal viewing region inset on a scroll container.
    ScrollPaddingTop(LengthPercentageAuto),
    ScrollPaddingRight(LengthPercentageAuto),
    ScrollPaddingBottom(LengthPercentageAuto),
    ScrollPaddingLeft(LengthPercentageAuto),
    /// `scroll-margin-*`: snap-area outset on a snap target, in pixels.
    ScrollMarginTop(f32),
    ScrollMarginRight(f32),
    ScrollMarginBottom(f32),
    ScrollMarginLeft(f32),
    /// `table-layout`: automatic or fixed column widths.
    TableLayout(TableLayout),
    /// `border-collapse`: separated or collapsed cell borders.
    BorderCollapse(BorderCollapse),
    /// `border-spacing`: horizontal and vertical cell spacing in pixels.
    BorderSpacing([f32; 2]),
    /// `caption-side`: the table edge a caption sits on.
    CaptionSide(CaptionSide),
    /// `empty-cells`: whether empty cells paint in the separated model.
    EmptyCells(EmptyCells),
}
