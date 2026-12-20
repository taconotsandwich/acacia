use serde::{Deserialize, Serialize};
pub mod declaration;
pub mod format;
pub mod registry;

pub use declaration::CssProperty;

mod animation;
mod background;
mod clip_path;
mod color;
mod filter;
mod gradient;
mod interaction;
mod mask;
mod outline;
mod scroll;
mod svg;
mod table;
mod text;
mod touch;
pub use animation::{FillMode, IterationCount, PlayState, PlaybackDirection};
pub use background::{
    BackgroundBox, BackgroundPosition, BackgroundPositionAxis, BackgroundRepeat, BackgroundSize, BackgroundSizeValue,
};
pub use clip_path::{ClipPath, ShapeRadius};
pub use color::{AutoColor, ColorOrCurrent, SvgPaint};
pub use filter::{DropShadow, FilterList, FilterOp};
pub use gradient::{
    BackgroundImage, Gradient, GradientColorSpace, GradientGeometry, GradientStop, HueInterpolation, LinearDirection,
};
pub use interaction::{
    AnchorName, Appearance, Cursor, CursorImage, InterestDelay, NavTarget, PointerEvents, PositionAlignment,
    PositionAnchor, PositionArea, PositionSide, PositionTryFallbacks, UserSelect,
};
pub use mask::{MaskClip, MaskMode};
pub use outline::{BorderStyle, OutlineStyle};
pub use scroll::{
    OverflowAnchor, Overscroll, ScrollBehavior, ScrollSnapAlign, ScrollSnapAlignValue, ScrollSnapAxis, ScrollSnapStop,
    ScrollSnapStrictness, ScrollSnapType, ScrollbarColors, ScrollbarGutter, ScrollbarWidth,
};
pub use svg::{StrokeLinecap, StrokeLinejoin};
pub use table::{BorderCollapse, CaptionSide, EmptyCells, TableLayout};
pub use text::{
    Direction, FontStyle, LineHeight, ListStylePosition, ListStyleType, OverflowWrap, TextAlign, TextAlignSpec,
    TextDecorationLine, TextDecorationSkipInk, TextDecorationStyle, TextDecorationThickness, TextFit, TextFitMethod,
    TextOverflow, TextRendering, TextShadow, TextSpacing, TextTransform, UnicodeBidi, VerticalAlign, WhiteSpace,
    WordBreak,
};
pub use touch::{TouchAction, TouchActionPermissions};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LengthPercentageAuto {
    Px(f32),
    Percent(f32),
    Auto,
    None,
    MinContent,
    MaxContent,
    FitContent,
    Content,
    Stretch,
    Calc(crate::calc::CalcId),
}

impl LengthPercentageAuto {
    /// Whether this box's content is replaced or in-flow.
    ///
    /// None when indefinite (`auto`, `none`, intrinsic sizing, `content`).
    pub fn resolve_definite(self, basis: f32) -> Option<f32> {
        match self {
            Self::Px(px) => Some(px),
            Self::Percent(pct) => Some(basis * pct / 100.0),
            Self::Calc(id) => Some(id.evaluate(basis)),
            Self::Auto
            | Self::None
            | Self::MinContent
            | Self::MaxContent
            | Self::FitContent
            | Self::Content
            | Self::Stretch => Option::None,
        }
    }
}

/// CSS `contain-intrinsic-block-size`: intrinsic block size fallback (`none`,
/// `<length>`, or `auto <length>`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum ContainIntrinsicBlockSize {
    /// No intrinsic block-size fallback.
    #[default]
    None,
    /// Fixed intrinsic block size in pixels.
    Length(f32),
    /// Remembered last rendered block size, falling back to `<length>` in pixels.
    AutoLength(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LengthPercentage {
    Px(f32),
    Percent(f32),
    Calc(crate::calc::CalcId),
}

impl LengthPercentage {
    /// Resolve this length or percentage against `basis` in pixels.
    pub fn resolve(self, basis: f32) -> f32 {
        match self {
            Self::Px(px) => px,
            Self::Percent(pct) => basis * pct / 100.0,
            Self::Calc(id) => id.evaluate(basis),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Display {
    Flex,
    Grid,
    Block,
    None,
    Inline,
    InlineBlock,
    InlineFlex,
    InlineGrid,
    FlowRoot,
    Contents,
    ListItem,
    Table,
    InlineTable,
    TableHeaderGroup,
    TableRowGroup,
    TableFooterGroup,
    TableRow,
    TableCell,
    TableCaption,
    TableColumn,
    TableColumnGroup,
}

/// CSS `float`: side floating within a block formatting context.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Float {
    #[default]
    None,
    Left,
    Right,
}

/// CSS `clear`: which floating edges an element moves below.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Clear {
    #[default]
    None,
    Left,
    Right,
    Both,
}

/// CSS `box-decoration-break`: how box fragments render decorations across breaks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoxDecorationBreak {
    #[default]
    Slice,
    Clone,
}

/// CSS `isolation`: whether the element forms a new stacking/isolation context.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Isolation {
    #[default]
    Auto,
    Isolate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlexDirection {
    Row,
    Column,
    RowReverse,
    ColumnReverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JustifyContent {
    FlexStart,
    FlexEnd,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
    Normal,
    Start,
    End,
    Stretch,
    Left,
    Right,
    SafeFlexStart,
    SafeFlexEnd,
    SafeCenter,
    SafeStart,
    SafeEnd,
    SafeLeft,
    SafeRight,
    UnsafeFlexStart,
    UnsafeFlexEnd,
    UnsafeCenter,
    UnsafeStart,
    UnsafeEnd,
    UnsafeLeft,
    UnsafeRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlignItems {
    FlexStart,
    FlexEnd,
    Center,
    Stretch,
    Baseline,
    Normal,
    Start,
    End,
    SelfStart,
    SelfEnd,
    Left,
    Right,
    FirstBaseline,
    LastBaseline,
    SafeFlexStart,
    SafeFlexEnd,
    SafeCenter,
    SafeStart,
    SafeEnd,
    SafeSelfStart,
    SafeSelfEnd,
    SafeLeft,
    SafeRight,
    UnsafeFlexStart,
    UnsafeFlexEnd,
    UnsafeCenter,
    UnsafeStart,
    UnsafeEnd,
    UnsafeSelfStart,
    UnsafeSelfEnd,
    UnsafeLeft,
    UnsafeRight,
}

/// CSS `box-sizing`: whether a definite `width`/`height` (and the min and max
/// bounds) names the content box or the border box.
///
/// `content-box` is the CSS initial value: the size names the content alone and
/// padding and border are added outside it. `border-box` makes the size include
/// them, so padding and border eat into the content instead of growing the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoxSizing {
    ContentBox,
    BorderBox,
}

/// CSS `align-content`: how a wrapped flex container's lines, or a grid's rows,
/// are distributed along the cross axis.
///
/// It has no effect on a single-line flex container, which is why `stretch`
/// (the initial value) reads as "no distribution" almost everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlignContent {
    FlexStart,
    FlexEnd,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
    Stretch,
    Normal,
    Start,
    End,
    SafeFlexStart,
    SafeFlexEnd,
    SafeCenter,
    SafeStart,
    SafeEnd,
    UnsafeFlexStart,
    UnsafeFlexEnd,
    UnsafeCenter,
    UnsafeStart,
    UnsafeEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZIndex {
    Auto,
    Integer(i32),
}

impl ZIndex {
    pub fn paint_order(self) -> i32 {
        match self {
            Self::Auto => 0,
            Self::Integer(value) => value,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlexWrap {
    NoWrap,
    Wrap,
    WrapReverse,
}

/// What a box does with the content that overflows it along one axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Overflow {
    /// The content spills out of the box and stays visible.
    Visible,
    /// The content is cut at the box's edge and cannot be scrolled to.
    Hidden,
    /// The content is cut at the box's edge, and the box is not a scroll
    /// container: what is cut off is unreachable, and no ancestor scrolls to
    /// it either.
    Clip,
    /// The content is cut at the box's edge and the box scrolls to it.
    Scroll,
    /// The content is cut at the box's edge and the box scrolls to it when
    /// there is anything to scroll to.
    Auto,
}

impl Overflow {
    /// Whether the box cuts what overflows it along this axis.
    pub fn clips(self) -> bool {
        !matches!(self, Overflow::Visible)
    }

    /// Whether the box can be scrolled along this axis.
    pub fn scrolls(self) -> bool {
        matches!(self, Overflow::Scroll | Overflow::Auto)
    }
}

/// A span no canvas reaches. An axis that clips nothing spans it, so one
/// rectangle carries both axes without infinities reaching scissor
/// arithmetic.
const UNBOUNDED: f32 = 1.0e7;

/// The used `overflow` of a box on both axes, which is what clipping, scroll
/// extents, wheel routing and hit testing are all derived from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverflowAxes {
    pub x: Overflow,
    pub y: Overflow,
}

impl OverflowAxes {
    /// The used values of an authored pair.
    ///
    /// CSS: an axis written `visible` beside an axis that is neither `visible`
    /// nor `clip` is used as `auto`, and one written `clip` beside such an axis
    /// is used as `hidden`. A box therefore never scrolls along one axis while
    /// spilling out of the other; only `clip` beside `visible` cuts one axis
    /// alone.
    pub fn used(x: Overflow, y: Overflow) -> Self {
        Self {
            x: used_axis(x, y),
            y: used_axis(y, x),
        }
    }

    /// Whether the box cuts what overflows it along either axis.
    pub fn clips(self) -> bool {
        self.x.clips() || self.y.clips()
    }

    /// Whether the box can be scrolled along either axis.
    pub fn scrolls(self) -> bool {
        self.x.scrolls() || self.y.scrolls()
    }

    /// The rectangle this box confines its descendants to, as
    /// `[x, y, width, height]`, given its border box in the same coordinates.
    ///
    /// `None` means the box confines them to nothing. An axis that clips keeps
    /// the border box's edges; an axis that does not spans further than any
    /// canvas, so the rectangle bounds only the axes that ask to be bounded.
    pub fn clip_box(self, border_box: [f32; 4]) -> Option<[f32; 4]> {
        if !self.clips() {
            return None;
        }
        let [x, y, width, height] = border_box;
        let (x, width) = if self.x.clips() {
            (x, width)
        } else {
            (-UNBOUNDED, 2.0 * UNBOUNDED)
        };
        let (y, height) = if self.y.clips() {
            (y, height)
        } else {
            (-UNBOUNDED, 2.0 * UNBOUNDED)
        };
        Some([x, y, width, height])
    }
}

/// One axis's used value beside `other`.
fn used_axis(axis: Overflow, other: Overflow) -> Overflow {
    if matches!(other, Overflow::Visible | Overflow::Clip) {
        return axis;
    }
    match axis {
        Overflow::Visible => Overflow::Auto,
        Overflow::Clip => Overflow::Hidden,
        contained => contained,
    }
}

/// What a `@container` rule may ask a box about.
///
/// A box that answers nothing is not a query container, and a query written
/// under it reads the nearest box above it that is one. An `inline-size`
/// container answers about the axis its children are laid out along and
/// nothing else: its block size is decided by what it contains, so a question
/// about that size would be a question about its own answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContainerType {
    /// Not a query container.
    Normal,
    /// A query container for the inline axis alone.
    InlineSize,
    /// A query container for both axes.
    Size,
}

impl ContainerType {
    /// Whether a box of this type answers container queries at all.
    pub fn is_container(self) -> bool {
        !matches!(self, ContainerType::Normal)
    }

    /// Whether it answers questions about its block axis.
    pub fn answers_block_axis(self) -> bool {
        matches!(self, ContainerType::Size)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Visibility {
    Visible,
    Hidden,
    /// Hidden; on a table row, row group, column or column group it also
    /// takes the track out of the table's rendered size (CSS 2.1 §17.5.5).
    Collapse,
}

mod track;
pub use track::{
    MAX_GRID_TRACK_NODES, MAX_GRID_TRACKS, TrackBreadth, TrackComponent, TrackRepeat, TrackSize, valid_track_template,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sides<T> {
    pub top: T,
    pub right: T,
    pub bottom: T,
    pub left: T,
}

impl<T: Clone> Sides<T> {
    pub fn all(value: T) -> Self {
        Self {
            top: value.clone(),
            right: value.clone(),
            bottom: value.clone(),
            left: value,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Position {
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

/// How a movement is paced: what fraction of it is done at each fraction of
/// its duration.
///
/// A single `box-shadow` value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoxShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur_radius: f32,
    pub spread_radius: f32,
    pub color: ColorOrCurrent,
    pub inset: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Corners<T> {
    pub top_left: T,
    pub top_right: T,
    pub bottom_right: T,
    pub bottom_left: T,
}

impl<T: Clone> Corners<T> {
    pub fn all(value: T) -> Self {
        Self {
            top_left: value.clone(),
            top_right: value.clone(),
            bottom_right: value.clone(),
            bottom_left: value,
        }
    }
}

/// Elliptical corner radius pair `(horizontal, vertical)` for `border-*-radius`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CornerRadius {
    pub x: LengthPercentage,
    pub y: LengthPercentage,
}

impl CornerRadius {
    pub const ZERO: Self = Self::circular(LengthPercentage::Px(0.0));

    pub const fn circular(radius: LengthPercentage) -> Self {
        Self { x: radius, y: radius }
    }

    pub const fn elliptical(x: LengthPercentage, y: LengthPercentage) -> Self {
        Self { x, y }
    }
}

/// Where a grid item sits on one axis. `None` is CSS `auto`: the item states
/// nothing about that edge and automatic placement decides it, so an item whose
/// two edges are both `auto` is placed entirely by [`GridAutoFlow`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GridLine {
    pub start: Option<i16>,
    pub end: Option<i16>,
}

/// One CSS `<grid-line>` endpoint on an axis.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GridEdge {
    #[default]
    Auto,
    Line(i16),
    Span(u16),
    Named(String),
    NamedLine {
        index: i16,
        name: String,
    },
    NamedSpan {
        count: u16,
        name: String,
    },
}

impl GridEdge {
    /// Numeric explicit line index when this edge names a bare integer line.
    pub fn as_numeric_line(&self) -> Option<i16> {
        match *self {
            Self::Line(line) => Some(line),
            _ => None,
        }
    }
}

/// Full CSS `grid-column` / `grid-row` start-and-end placement specification.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GridPlacementSpec {
    pub start: GridEdge,
    pub end: GridEdge,
}

/// CSS `grid-template-areas` grid cell matrix (`Vec` of rows; empty = `none`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GridTemplateAreas(pub Vec<Vec<Option<String>>>);

/// CSS `grid-auto-flow`: the axis automatic placement fills first, and whether
/// it packs densely.
///
/// Sparse placement never moves the cursor backwards, so an item that does not
/// fit after the previous one leaves a hole behind. Dense placement restarts
/// the search at the beginning of the grid for every item, so a later item
/// small enough to fit an earlier hole backfills it. That changes where a box
/// lands, never what order it paints or hit-tests in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GridAutoFlow {
    Row,
    Column,
    RowDense,
    ColumnDense,
}

/// A single `border-image-slice` value. A bare number is a length in **source
/// image pixels**; a percentage is relative to the source image's size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BorderImageSliceValue {
    /// Pixels of the source image.
    Number(f32),
    /// Percentage of the source image (0-100), relative to width for the
    /// horizontal slices and height for the vertical slices.
    Percent(f32),
}

/// A single `border-image-width` value: the size of the destination border-image
/// area edge, in the element's coordinate space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BorderImageWidthValue {
    /// Length in pixels.
    Px(f32),
    /// Multiple of the element's corresponding `border-width`.
    Number(f32),
    /// `auto`: use the slice's intrinsic size. Pixel slices resolve to their
    /// pixel value; percent slices fall back to the element's `border-width`
    /// (the source image's natural size is not known at paint time).
    Auto,
}

/// How a border image's edges fill the space between its corners. `stretch` is
/// the only mode this runtime paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BorderImageRepeat {
    Stretch,
}

/// Resolved `border-image` properties. `source` empty means no border image is
/// set and nine-slice painting is skipped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BorderImage {
    /// Image key/url, or empty for `none`.
    pub source: String,
    /// Slice insets `[top, right, bottom, left]`.
    pub slice: Sides<BorderImageSliceValue>,
    /// `fill` keyword: when set, the middle region is painted too.
    pub fill: bool,
    /// Destination edge widths `[top, right, bottom, left]`.
    pub width: Sides<BorderImageWidthValue>,
}

impl Default for BorderImage {
    fn default() -> Self {
        Self {
            source: String::new(),
            // CSS initial slice is 100%; width `auto` defers to the slice.
            slice: Sides::all(BorderImageSliceValue::Percent(100.0)),
            fill: false,
            width: Sides::all(BorderImageWidthValue::Auto),
        }
    }
}

/// One piece of a multi-token CSS `content` value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeneratedContentPart {
    Text(String),
    Attr(String),
}

/// What a derived box's `content` says it holds.
///
/// A box exists because its `content` is neither `None` nor `Normal`: that is the
/// whole condition, so the value decides both whether the runtime keeps a derived
/// box and what the box shows. The computed value is always resolved text --
/// an authored `attr(name)` is read while the style is computed, so nothing
/// downstream re-reads the document.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum GeneratedContent {
    /// Explicit `none`: no box.
    None,
    /// One box holding this text.
    Text(String),
    /// One box holding the value the document gave this attribute of the
    /// owner. This is a specified value only:
    /// [`crate::StyleResolver::resolve_pseudo_element`] reads the attribute as
    /// it stores the style, so a stored `content` is never one of these.
    Attr(String),
    /// Initial `normal`: computes to no box on `::before`/`::after` and normal
    /// children elsewhere.
    #[default]
    Normal,
    /// Multi-token list of strings and `attr()` entries before attribute resolution.
    Parts(Vec<GeneratedContentPart>),
}

impl GeneratedContent {
    /// Whether this `content` produces a derived box on `::before` / `::after`.
    pub fn derives_box(&self) -> bool {
        !matches!(self, Self::None | Self::Normal)
    }

    /// The text a box holds, or `None` when there is no box.
    ///
    /// An unread `attr()` is not text: it is the name of an attribute nobody
    /// has looked up yet, and no stored style holds one.
    pub fn text(&self) -> Option<&str> {
        match self {
            GeneratedContent::None
            | GeneratedContent::Normal
            | GeneratedContent::Attr(_)
            | GeneratedContent::Parts(_) => Option::None,
            GeneratedContent::Text(text) => Some(text),
        }
    }

    /// This content with any `attr()` read against `attribute`.
    ///
    /// An attribute the element does not carry reads as the empty string, so
    /// the box the rule asked for still exists and simply holds no text. That
    /// keeps one rule -- content that is not `none` is a box -- instead of a
    /// second one about attributes, and an author who wants the box only where
    /// the attribute is writes the attribute selector that says so.
    pub fn resolve_attr(self, mut attribute: impl FnMut(&str) -> Option<String>) -> Self {
        match self {
            GeneratedContent::Attr(name) => GeneratedContent::Text(attribute(&name).unwrap_or_default()),
            GeneratedContent::Parts(parts) => {
                let mut combined = String::new();
                for part in parts {
                    match part {
                        GeneratedContentPart::Text(text) => combined.push_str(&text),
                        GeneratedContentPart::Attr(name) => {
                            if let Some(value) = attribute(&name) {
                                combined.push_str(&value);
                            }
                        }
                    }
                }
                GeneratedContent::Text(combined)
            }
            resolved => resolved,
        }
    }
}

/// Custom UI material referenced by an element (`none | url("...") | url("asset:<uuid>")`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MaterialSource {
    /// No custom material.
    #[default]
    None,
    /// A project/asset key or URL string.
    Url(String),
    /// A resolved asset identifier.
    Asset(acacia_core::AssetId),
}
