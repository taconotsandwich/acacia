use serde::{Deserialize, Serialize};

pub mod declaration;
pub(crate) mod from_value;
pub mod registry;

pub use declaration::CssProperty;

mod animation;
mod color;
mod image;
mod interaction;
mod outline;
mod text;
mod touch;
pub use animation::*;
pub use color::*;
pub use image::*;
pub use interaction::*;
pub use outline::*;
pub use text::*;
pub use touch::*;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LengthPercentageAuto {
    Px(f32),
    Percent(f32),
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LengthPercentage {
    Px(f32),
    Percent(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BackgroundSizeValue {
    Auto,
    Length(LengthPercentage),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BackgroundSize {
    Explicit {
        width: BackgroundSizeValue,
        height: BackgroundSizeValue,
    },
    Cover,
    Contain,
}

impl Default for BackgroundSize {
    fn default() -> Self {
        Self::Explicit {
            width: BackgroundSizeValue::Auto,
            height: BackgroundSizeValue::Auto,
        }
    }
}

/// A single axis of `background-position`.
///
/// `Offset` follows the CSS percentage rule and resolves percentages against
/// the space left after sizing the image. `Start` and `End` represent explicit
/// edge-offset syntax such as `left 12px` and `bottom 10%`; their percentages
/// resolve against the background positioning area.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BackgroundPositionAxis {
    Offset(LengthPercentage),
    Start(LengthPercentage),
    End(LengthPercentage),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BackgroundPosition {
    pub x: BackgroundPositionAxis,
    pub y: BackgroundPositionAxis,
}

impl BackgroundPosition {
    /// `50% 50%`: the initial value of `object-position`, which centres a
    /// replaced image in whatever space its fit leaves over.
    pub const CENTER: Self = Self {
        x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
        y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
    };
}

impl Default for BackgroundPosition {
    fn default() -> Self {
        Self {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
        }
    }
}

/// One of the three boxes CSS gives every element, named by `background-clip`
/// as the area the element's background paints inside.
///
/// The background is painted, not scissored, into this box: the colour is one
/// rounded rect and the image is one quad, so the box *is* the clip and the
/// rounded corners survive it. A scissor is axis-aligned and would square them
/// off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackgroundBox {
    /// Out to the outer edge of the border: the CSS initial value, and the
    /// whole box every background painted before clipping existed.
    #[default]
    BorderBox,
    /// Inside the border, so a translucent border shows what is behind the
    /// element rather than the element's own background.
    PaddingBox,
    /// Inside the padding as well, so the background reaches only as far as the
    /// content does.
    ContentBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundRepeatStyle {
    Repeat,
    NoRepeat,
    Space,
    Round,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundRepeat {
    pub x: BackgroundRepeatStyle,
    pub y: BackgroundRepeatStyle,
}

impl Default for BackgroundRepeat {
    fn default() -> Self {
        Self {
            x: BackgroundRepeatStyle::Repeat,
            y: BackgroundRepeatStyle::Repeat,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Display {
    Flex,
    Grid,
    Block,
    None,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlignItems {
    FlexStart,
    FlexEnd,
    Center,
    Stretch,
    Baseline,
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TrackSize {
    Px(f32),
    Percent(f32),
    Fr(f32),
    MinContent,
    MaxContent,
    Auto,
}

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
}

/// How a movement is paced: what fraction of it is done at each fraction of
/// its duration.
///
/// The five keyword curves are the cubic Beziers CSS names them after, kept as
/// their own variants so an authored `ease` stays the word it was written as.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TimingFunction {
    Ease,
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// `cubic-bezier(x1, y1, x2, y2)`.
    CubicBezier(CubicBezier),
    /// `steps(<count>, <position>)`.
    Steps(Steps),
}

/// The two control points of an authored `cubic-bezier()` curve.
///
/// Both x coordinates are within [0, 1], which is what keeps the curve a
/// function of time; the y coordinates are free, so a value may overshoot.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

/// An authored `steps()` curve: how many equal jumps the movement is made of,
/// and where in each interval the jump happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Steps {
    /// Always at least one, and at least two for [`StepPosition::JumpNone`].
    pub count: u32,
    pub position: StepPosition,
}

/// Where a stepped timing function jumps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepPosition {
    /// Jump at the start of each interval; authored `start` normalizes here.
    JumpStart,
    /// Jump at the end of each interval; authored `end` normalizes here.
    JumpEnd,
    /// Jump at neither end.
    JumpNone,
    /// Jump at both ends.
    JumpBoth,
}

/// A single `box-shadow` value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoxShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur_radius: f32,
    pub spread_radius: f32,
    pub color: Color,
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

/// Where a grid item sits on one axis. `None` is CSS `auto`: the item states
/// nothing about that edge and automatic placement decides it, so an item whose
/// two edges are both `auto` is placed entirely by [`GridAutoFlow`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GridLine {
    pub start: Option<i16>,
    pub end: Option<i16>,
}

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

/// What a derived box's `content` says it holds.
///
/// A box exists because its `content` is not `None`: that is the whole
/// condition, so the value decides both whether the runtime keeps a derived
/// box and what the box shows. The computed value is always resolved text --
/// an authored `attr(name)` is read while the style is computed, so nothing
/// downstream re-reads the document.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum GeneratedContent {
    /// No box. The initial value, and what every element that no rule names a
    /// pseudo-element on computes.
    #[default]
    None,
    /// One box holding this text.
    Text(String),
    /// One box holding the value the document gave this attribute of the
    /// owner. This is a specified value only:
    /// [`crate::StyleResolver::resolve_pseudo_element`] reads the attribute as
    /// it stores the style, so a stored `content` is never one of these.
    Attr(String),
}

impl GeneratedContent {
    /// The text a box holds, or `None` when there is no box.
    ///
    /// An unread `attr()` is not text: it is the name of an attribute nobody
    /// has looked up yet, and no stored style holds one.
    pub fn text(&self) -> Option<&str> {
        match self {
            GeneratedContent::None | GeneratedContent::Attr(_) => Option::None,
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
    pub fn resolve_attr(self, attribute: impl FnOnce(&str) -> Option<String>) -> Self {
        match self {
            GeneratedContent::Attr(name) => {
                GeneratedContent::Text(attribute(&name).unwrap_or_default())
            }
            resolved => resolved,
        }
    }
}
