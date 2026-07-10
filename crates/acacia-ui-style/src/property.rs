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

#[derive(Debug, Clone, PartialEq)]
pub enum CssProperty {
    Display(Display),
    FlexDirection(FlexDirection),
    JustifyContent(JustifyContent),
    AlignItems(AlignItems),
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
    LineHeight(f32),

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
    Top(LengthPercentageAuto),
    Right(LengthPercentageAuto),
    Bottom(LengthPercentageAuto),
    Left(LengthPercentageAuto),

    Transition(Vec<Transition>),
    BackgroundImage(String),
    BoxShadow(Vec<BoxShadow>),
}
