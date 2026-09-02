use serde::{Deserialize, Serialize};

pub mod registry;

use acacia_ui_api::UiPropertyId;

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

impl Default for BackgroundPosition {
    fn default() -> Self {
        Self {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
        }
    }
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

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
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

/// The `normal | <length>` value shared by CSS `letter-spacing`, which spaces
/// every shaped cluster, and CSS `word-spacing`, which spaces only the word
/// separators. The two properties differ in where the spacing lands, not in
/// what an author may write.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TextSpacing {
    /// The font's own advances, with nothing added.
    Normal,
    /// A pixel length. Negative values tighten the text.
    Px(f32),
}

impl TextSpacing {
    /// The spacing to add at each affected boundary, in logical pixels.
    ///
    /// `normal` is zero spacing: this engine never redistributes spacing for
    /// justification, so `normal` and `0px` shape identically.
    pub fn resolve(self) -> f32 {
        match self {
            Self::Normal => 0.0,
            Self::Px(value) => value,
        }
    }
}

/// CSS `overflow-wrap`: whether a word too long for its line may be broken
/// rather than left to overflow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverflowWrap {
    /// Break only where Unicode offers an opportunity. A word longer than the
    /// line overflows it.
    #[default]
    Normal,
    /// Break inside a word when it cannot fit a line of its own.
    BreakWord,
    /// The same breaking as `break-word`. The two differ only in intrinsic
    /// sizing, where `anywhere` lets the emergency breaks shrink a box's
    /// min-content width and `break-word` does not.
    Anywhere,
}

/// CSS `word-break`: how breaking works inside a word.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WordBreak {
    /// Unicode's opportunities as they come, which break between the
    /// characters of scripts written without spaces.
    #[default]
    Normal,
    /// Break between any two characters, whether or not the word would fit.
    BreakAll,
    /// Suppress the opportunities inside a word, so a script written without
    /// spaces breaks only where punctuation or a space allows it.
    KeepAll,
}

/// CSS `text-overflow`: how a line that does not fit its box ends.
///
/// This is a property of the block container, not of the text inside it, and
/// like CSS it is not inherited: a box states how its own lines end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextOverflow {
    /// Keep every cluster. The box clips whatever hangs out of it, mid-glyph if
    /// that is where its edge falls.
    #[default]
    Clip,
    /// Replace the clusters that hang out of the box with a horizontal
    /// ellipsis, placed so that the ellipsis itself stays inside the box.
    Ellipsis,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    Center,
    Right,
    Justify,
}

/// How white space in an element's text is collapsed and whether its lines
/// wrap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WhiteSpace {
    Normal,
    Nowrap,
    Pre,
    PreWrap,
    PreLine,
    BreakSpaces,
}

impl WhiteSpace {
    /// Whether a segment break in the source survives preparation as a forced
    /// line break instead of collapsing with the white space around it.
    pub fn preserves_breaks(self) -> bool {
        !matches!(self, Self::Normal | Self::Nowrap)
    }

    /// Whether a run of spaces and tabs is kept verbatim instead of collapsing
    /// to a single space.
    pub fn preserves_spaces(self) -> bool {
        matches!(self, Self::Pre | Self::PreWrap | Self::BreakSpaces)
    }

    /// Whether lines break to fit the available width.
    pub fn wraps(self) -> bool {
        !matches!(self, Self::Nowrap | Self::Pre)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Overflow {
    Visible,
    Hidden,
    Scroll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointerEvents {
    Auto,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Visibility {
    Visible,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cursor {
    Default,
    Pointer,
    Text,
    Grab,
    Grabbing,
    NotAllowed,
    CursorNone,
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

/// Easing function for CSS transitions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TimingFunction {
    Ease,
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
}

/// What one `transition` entry animates.
///
/// Authored names are resolved to canonical longhand identifiers while parsing,
/// so nothing downstream matches property names as strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionProperty {
    /// `all`: every longhand that interpolates.
    All,
    /// The longhands one authored name covers: itself when it names a longhand,
    /// every longhand it writes when it names a shorthand.
    Longhands(Vec<UiPropertyId>),
}

impl TransitionProperty {
    /// Whether this entry animates the longhand `id`.
    pub fn matches(&self, id: UiPropertyId) -> bool {
        match self {
            Self::All => true,
            Self::Longhands(ids) => ids.contains(&id),
        }
    }
}

/// A single `transition` entry: which property, how long, and what easing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub property: TransitionProperty,
    pub duration_secs: f32,
    pub timing_function: TimingFunction,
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

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GridLine {
    pub start: i16,
    pub end: i16,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CssProperty {
    Display(Display),
    FlexDirection(FlexDirection),
    JustifyContent(JustifyContent),
    AlignItems(AlignItems),
    AlignSelf(Option<AlignItems>),
    FlexGrow(f32),
    FlexShrink(f32),
    FlexBasis(LengthPercentageAuto),
    FlexWrap(FlexWrap),
    AlignContent(AlignContent),
    RowGap(LengthPercentage),
    ColumnGap(LengthPercentage),

    Width(LengthPercentageAuto),
    Height(LengthPercentageAuto),
    MinWidth(LengthPercentageAuto),
    MaxWidth(LengthPercentageAuto),
    MinHeight(LengthPercentageAuto),
    MaxHeight(LengthPercentageAuto),
    BoxSizing(BoxSizing),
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

    Color(Color),
    BackgroundColor(Color),

    BorderTopColor(Color),
    BorderRightColor(Color),
    BorderBottomColor(Color),
    BorderLeftColor(Color),

    BorderTopLeftRadius(LengthPercentage),
    BorderTopRightRadius(LengthPercentage),
    BorderBottomRightRadius(LengthPercentage),
    BorderBottomLeftRadius(LengthPercentage),

    Opacity(f32),

    FontFamily(String),
    FontSize(LengthPercentage),
    FontWeight(u16),
    LineHeight(LineHeight),
    LetterSpacing(TextSpacing),
    WordSpacing(TextSpacing),

    TextAlign(TextAlign),
    WhiteSpace(WhiteSpace),
    OverflowWrap(OverflowWrap),
    WordBreak(WordBreak),
    TextOverflow(TextOverflow),
    Overflow(Overflow),
    PointerEvents(PointerEvents),
    Visibility(Visibility),
    Cursor(Cursor),

    GridTemplateColumns(Vec<TrackSize>),
    GridTemplateRows(Vec<TrackSize>),
    GridColumn(GridLine),
    GridRow(GridLine),
    /// `grid-auto-columns` / `grid-auto-rows`: the sizing functions the tracks
    /// a grid creates outside its template take, cycled once the list runs out.
    /// `auto` is that list with one entry rather than a keyword, so every value
    /// this property holds has the same shape.
    GridAutoColumns(Vec<TrackSize>),
    GridAutoRows(Vec<TrackSize>),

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
}
