#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthPercentageAuto {
    Px(f32),
    Percent(f32),
    Auto,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LengthPercentage {
    Px(f32),
    Percent(f32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BackgroundSizeValue {
    Auto,
    Length(LengthPercentage),
}

#[derive(Debug, Clone, Copy, PartialEq)]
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
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BackgroundPositionAxis {
    Offset(LengthPercentage),
    Start(LengthPercentage),
    End(LengthPercentage),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BackgroundPosition {
    pub x: BackgroundPositionAxis,
    pub y: BackgroundPositionAxis,
}

impl Default for BackgroundPosition {
    fn default() -> Self {
        Self {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundRepeatStyle {
    Repeat,
    NoRepeat,
    Space,
    Round,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Flex,
    Grid,
    Block,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlexDirection {
    Row,
    Column,
    RowReverse,
    ColumnReverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JustifyContent {
    FlexStart,
    FlexEnd,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignItems {
    FlexStart,
    FlexEnd,
    Center,
    Stretch,
    Baseline,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineHeight {
    Normal,
    Number(f32),
    Px(f32),
    Percent(f32),
}

impl LineHeight {
    pub fn resolve(self, font_size: f32) -> f32 {
        match self {
            Self::Normal => font_size * 1.2,
            Self::Number(value) => font_size * value,
            Self::Px(value) => value,
            Self::Percent(value) => font_size * value / 100.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlexWrap {
    NoWrap,
    Wrap,
    WrapReverse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    Visible,
    Hidden,
    Scroll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerEvents {
    Auto,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Visible,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    Default,
    Pointer,
    Text,
    Grab,
    Grabbing,
    NotAllowed,
    CursorNone,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TrackSize {
    Px(f32),
    Percent(f32),
    Fr(f32),
    MinContent,
    MaxContent,
    Auto,
}

#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Static,
    Relative,
    Absolute,
}

/// Easing function for CSS transitions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimingFunction {
    Ease,
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

/// A single `transition` entry: which property, how long, and what easing.
#[derive(Debug, Clone, PartialEq)]
pub struct Transition {
    pub property: String,
    pub duration_secs: f32,
    pub timing_function: TimingFunction,
}

/// A single `box-shadow` value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur_radius: f32,
    pub spread_radius: f32,
    pub color: Color,
    pub inset: bool,
}

#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLine {
    pub start: i16,
    pub end: i16,
}

/// A single `border-image-slice` value. A bare number is a length in **source
/// image pixels**; a percentage is relative to the source image's size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BorderImageSliceValue {
    /// Pixels of the source image.
    Number(f32),
    /// Percentage of the source image (0-100), relative to width for the
    /// horizontal slices and height for the vertical slices.
    Percent(f32),
}

/// A single `border-image-width` value: the size of the destination border-image
/// area edge, in the element's coordinate space.
#[derive(Debug, Clone, Copy, PartialEq)]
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
#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, PartialEq)]
pub enum CssProperty {
    Display(Display),
    FlexDirection(FlexDirection),
    JustifyContent(JustifyContent),
    AlignItems(AlignItems),
    AlignSelf(Option<AlignItems>),
    Flex(f32, f32, LengthPercentageAuto),
    FlexGrow(f32),
    FlexShrink(f32),
    FlexBasis(LengthPercentageAuto),
    FlexWrap(FlexWrap),
    Gap(LengthPercentage),

    Width(LengthPercentageAuto),
    Height(LengthPercentageAuto),
    MinWidth(LengthPercentageAuto),
    MaxWidth(LengthPercentageAuto),
    MinHeight(LengthPercentageAuto),
    MaxHeight(LengthPercentageAuto),

    MarginTop(LengthPercentageAuto),
    MarginRight(LengthPercentageAuto),
    MarginBottom(LengthPercentageAuto),
    MarginLeft(LengthPercentageAuto),
    /// Shorthand: top, right, bottom, left.
    Margin(
        LengthPercentageAuto,
        LengthPercentageAuto,
        LengthPercentageAuto,
        LengthPercentageAuto,
    ),

    PaddingTop(LengthPercentage),
    PaddingRight(LengthPercentage),
    PaddingBottom(LengthPercentage),
    PaddingLeft(LengthPercentage),
    /// Shorthand: top, right, bottom, left.
    Padding(
        LengthPercentage,
        LengthPercentage,
        LengthPercentage,
        LengthPercentage,
    ),

    BorderTopWidth(LengthPercentage),
    BorderRightWidth(LengthPercentage),
    BorderBottomWidth(LengthPercentage),
    BorderLeftWidth(LengthPercentage),
    /// Shorthand: top, right, bottom, left.
    BorderWidth(
        LengthPercentage,
        LengthPercentage,
        LengthPercentage,
        LengthPercentage,
    ),

    Color(Color),
    BackgroundColor(Color),

    BorderTopColor(Color),
    BorderRightColor(Color),
    BorderBottomColor(Color),
    BorderLeftColor(Color),
    /// Shorthand: top, right, bottom, left.
    BorderColor(Color, Color, Color, Color),

    BorderTopLeftRadius(LengthPercentage),
    BorderTopRightRadius(LengthPercentage),
    BorderBottomRightRadius(LengthPercentage),
    BorderBottomLeftRadius(LengthPercentage),
    /// Shorthand: top-left, top-right, bottom-right, bottom-left.
    BorderRadius(
        LengthPercentage,
        LengthPercentage,
        LengthPercentage,
        LengthPercentage,
    ),

    Opacity(f32),

    FontFamily(String),
    FontSize(LengthPercentage),
    FontWeight(u16),
    LineHeight(LineHeight),

    TextAlign(TextAlign),
    Overflow(Overflow),
    PointerEvents(PointerEvents),
    Visibility(Visibility),
    Cursor(Cursor),

    GridTemplateColumns(Vec<TrackSize>),
    GridTemplateRows(Vec<TrackSize>),
    GridColumn(GridLine),
    GridRow(GridLine),

    Position(Position),
    ZIndex(ZIndex),
    Top(LengthPercentageAuto),
    Right(LengthPercentageAuto),
    Bottom(LengthPercentageAuto),
    Left(LengthPercentageAuto),

    Transition(Vec<Transition>),
    BackgroundImage(String),
    BackgroundSize(BackgroundSize),
    BackgroundPosition(BackgroundPosition),
    BackgroundRepeat(BackgroundRepeat),
    BoxShadow(Vec<BoxShadow>),

    BorderImageSource(String),
    /// Sides plus the `fill` keyword.
    BorderImageSlice(Sides<BorderImageSliceValue>, bool),
    BorderImageWidth(Sides<BorderImageWidthValue>),
    /// V1's supported `border-image-repeat` value, `stretch`.
    BorderImageRepeat,
    /// The `border-image` shorthand, resolved to the full struct.
    BorderImage(BorderImage),
}
