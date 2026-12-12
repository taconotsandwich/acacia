use std::sync::Arc;

use crate::MaterialSource;

use acacia_core::Color;
use acacia_curve::Ease;
use acacia_ui_api::{UiBlendMode, UiFillRule, UiImageSampler, UiObjectFit};

use crate::custom::{CustomDependencies, CustomProperties};
use crate::dimension::Angle;
use crate::property::{
    AlignContent, AlignItems, AnchorName, Appearance, AudioCues, AutoColor, BackgroundBox, BackgroundImage,
    BackgroundPosition, BackgroundRepeat, BackgroundSize, BorderCollapse, BorderImage, BorderStyle, BoxDecorationBreak,
    BoxShadow, BoxSizing, CaptionSide, Clear, ClipPath, ColorOrCurrent, ContainIntrinsicBlockSize, ContainerType,
    Corners, Cursor, Direction, Display, EmptyCells, FillMode, FilterList, FlexDirection, FlexWrap, Float, FontStyle,
    GeneratedContent, GridAutoFlow, GridLine, GridPlacementSpec, GridTemplateAreas, InterestDelay, Isolation,
    IterationCount, JustifyContent, LengthPercentage, LengthPercentageAuto, LineHeight, ListStylePosition,
    ListStyleType, MaskClip, MaskMode, NavTarget, OutlineStyle, Overflow, OverflowAnchor, OverflowAxes, OverflowWrap,
    Overscroll, PlayState, PlaybackDirection, PointerEvents, Position, PositionAnchor, PositionArea,
    PositionTryFallbacks, ScrollBehavior, ScrollSnapAlign, ScrollSnapStop, ScrollSnapType, ScrollbarColors,
    ScrollbarGutter, ScrollbarLength, ScrollbarTrackPress, ScrollbarWidth, Sides, StrokeLinecap, StrokeLinejoin,
    SvgPaint, TableLayout, TextAlign, TextAlignSpec, TextDecorationLine, TextDecorationSkipInk, TextDecorationStyle,
    TextDecorationThickness, TextFit, TextOverflow, TextRendering, TextShadow, TextSpacing, TextTransform, TouchAction,
    TrackBreadth, TrackComponent, TrackSize, UnicodeBidi, UserSelect, VerticalAlign, Visibility, WhiteSpace, WordBreak,
    ZIndex,
};
use crate::transform::{BackfaceVisibility, Perspective, Scale, TransformList, TransformOrigin, Translate};
use crate::transition::TransitionTarget;
use crate::units::{Dependencies as UnitDependencies, INITIAL_FONT_SIZE};

/// Sorted map of authored custom material properties (`material-<prop>`).
/// Supports reserving key slots so immediate runtime drivers can update or
/// clear entries without heap allocations once prepared.
#[derive(Debug, Clone, Default)]
pub struct MaterialPropertyMap {
    entries: Vec<(String, Option<acacia_value::Value>)>,
}

impl MaterialPropertyMap {
    pub fn new() -> Self {
        Self::default()
    }

    fn index_of(&self, key: &str) -> Result<usize, usize> {
        self.entries.binary_search_by(|(k, _)| k.as_str().cmp(key))
    }

    pub fn reserve_slot(&mut self, key: &str) {
        if let Err(pos) = self.index_of(key) {
            self.entries.insert(pos, (key.to_owned(), None));
        }
    }

    pub fn get(&self, key: &str) -> Option<&acacia_value::Value> {
        let pos = self.index_of(key).ok()?;
        self.entries[pos].1.as_ref()
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut acacia_value::Value> {
        let pos = self.index_of(key).ok()?;
        self.entries[pos].1.as_mut()
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn insert(&mut self, key: String, value: acacia_value::Value) -> Option<acacia_value::Value> {
        match self.index_of(&key) {
            Ok(pos) => self.entries[pos].1.replace(value),
            Err(pos) => {
                self.entries.insert(pos, (key, Some(value)));
                None
            }
        }
    }

    pub fn insert_in_place(&mut self, key: &str, value: acacia_value::Value) -> Option<acacia_value::Value> {
        match self.index_of(key) {
            Ok(pos) => self.entries[pos].1.replace(value),
            Err(pos) => {
                self.entries.insert(pos, (key.to_owned(), Some(value)));
                None
            }
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<acacia_value::Value> {
        let pos = self.index_of(key).ok()?;
        self.entries[pos].1.take()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &acacia_value::Value)> {
        self.entries.iter().filter_map(|(k, v)| v.as_ref().map(|val| (k, val)))
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.iter().map(|(k, _)| k)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.iter().all(|(_, v)| v.is_none())
    }
}

impl PartialEq for MaterialPropertyMap {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComputedStyle {
    pub display: Display,
    pub flex_direction: FlexDirection,
    pub justify_content: JustifyContent,
    pub justify_items: AlignItems,
    pub justify_self: Option<AlignItems>,
    pub align_items: AlignItems,
    pub align_self: Option<AlignItems>,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_basis: LengthPercentageAuto,
    pub flex_wrap: FlexWrap,
    pub align_content: AlignContent,
    pub float: Float,
    pub clear: Clear,
    pub vertical_align: VerticalAlign,
    pub box_decoration_break: BoxDecorationBreak,
    /// CSS `row-gap`: the gap between flex lines, or between grid rows.
    pub row_gap: LengthPercentage,
    /// CSS `column-gap`: the gap between items within a flex line, or between
    /// grid columns.
    pub column_gap: LengthPercentage,
    /// CSS `order`: where this box sits in its flex or grid container's visual
    /// order. Layout, paint and hit testing walk that order; the document keeps
    /// the order the box was authored in.
    pub order: i32,

    pub width: LengthPercentageAuto,
    pub height: LengthPercentageAuto,
    pub min_width: LengthPercentageAuto,
    pub max_width: LengthPercentageAuto,
    pub min_height: LengthPercentageAuto,
    pub max_height: LengthPercentageAuto,
    /// CSS `box-sizing`: whether the sizing longhands above name the content
    /// box or the border box.
    pub box_sizing: BoxSizing,
    /// CSS `contain-intrinsic-block-size`: intrinsic block-size fallback when
    /// virtualization estimates unmeasured rows.
    pub contain_intrinsic_block_size: ContainIntrinsicBlockSize,
    /// CSS `aspect-ratio`. `None` is `auto`; a value is the width-to-height
    /// ratio the box keeps when one axis is left to be derived.
    pub aspect_ratio: Option<f32>,

    pub margin: Sides<LengthPercentageAuto>,
    pub padding: Sides<LengthPercentage>,
    pub border_width: Sides<LengthPercentage>,
    pub border_style: Sides<BorderStyle>,

    pub color: Color,
    pub accent_color: AutoColor,
    pub background_color: Color,
    pub border_color: Sides<Color>,
    /// Whether each border side currently tracks the element's own `color` (`currentcolor`).
    pub border_color_current: Sides<bool>,
    pub border_radius: Corners<LengthPercentage>,
    /// Vertical corner radii for elliptical `border-radius` pairs; tracks
    /// `border_radius` unless explicitly specified otherwise.
    pub border_radius_y: Corners<LengthPercentage>,

    pub opacity: f32,

    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub font_style: FontStyle,
    pub line_height: LineHeight,
    pub letter_spacing: TextSpacing,
    pub word_spacing: TextSpacing,

    pub text_align: TextAlign,
    pub text_align_spec: TextAlignSpec,
    pub white_space: WhiteSpace,
    pub overflow_wrap: OverflowWrap,
    pub word_break: WordBreak,
    pub text_overflow: TextOverflow,
    pub text_decoration_line: TextDecorationLine,
    pub text_decoration_color: ColorOrCurrent,
    pub text_decoration_thickness: TextDecorationThickness,
    pub text_decoration_style: TextDecorationStyle,
    pub text_indent: LengthPercentage,
    pub text_underline_offset: LengthPercentageAuto,
    pub text_decoration_skip_ink: TextDecorationSkipInk,
    pub list_style_type: ListStyleType,
    pub list_style_position: ListStylePosition,
    pub direction: Direction,
    pub unicode_bidi: UnicodeBidi,
    pub text_transform: TextTransform,
    /// How wide a stroke is drawn along each glyph's outline, in pixels, and in
    /// what colour, plus the glyph fill colour separate from `color`. All
    /// three inherit, the way `color` does.
    pub text_stroke_width: f32,
    pub text_stroke_color: ColorOrCurrent,
    pub text_fill_color: ColorOrCurrent,
    /// The hard shadow drawn behind the glyphs. Inherited, as `color` is.
    pub text_shadow: TextShadow,
    /// How a text's font size adjusts to fit its box's width. Inherited, as
    /// `font-size` is, so it reaches the text nodes under the element.
    pub text_fit: TextFit,
    /// CSS `text-rendering`: whether glyphs favor pixel-grid bitmap rasterization
    /// or geometric precision (SDF). Inherited alongside font properties.
    pub text_rendering: TextRendering,
    /// CSS `overflow-x` and `overflow-y` as authored. What the box actually
    /// does is [`ComputedStyle::overflow`], which applies the CSS rule that
    /// pairs the two axes.
    pub overflow_x: Overflow,
    pub overflow_y: Overflow,
    /// CSS `overscroll-behavior-x` and `overscroll-behavior-y`: whether a
    /// scroll this box has no more room for carries on to the boxes that hold
    /// it. Not inherited, and read only where a scroll is routed, so a box
    /// that does not scroll is never asked.
    pub overscroll_behavior_x: Overscroll,
    pub overscroll_behavior_y: Overscroll,
    /// `-acacia-scrollbar-step`: how far a click on a scrollbar button steps.
    pub acacia_scrollbar_step: ScrollbarLength,
    /// `-acacia-scrollbar-track-press`: what a press on the bar beside the thumb does.
    pub acacia_scrollbar_track_press: ScrollbarTrackPress,
    /// `-acacia-scrollbar-glyph-radius`: tip radius of a scrollbar button triangle.
    pub acacia_scrollbar_glyph_radius: ScrollbarLength,
    /// CSS `container-type`: what a `@container` rule may ask this box about.
    /// A box that answers nothing is not a query container, and the queries
    /// written under it read the nearest box above it that is one.
    pub container_type: ContainerType,
    /// CSS `container-name`: the name a `@container` rule may call this box
    /// by. `None` is `none`; a named box still answers the queries that name
    /// no container.
    pub container_name: Option<String>,
    /// CSS `pointer-events`. Inherited: `None` skips hitting this element
    /// while still traversing descendants that specify `Auto`.
    pub pointer_events: PointerEvents,
    /// CSS `appearance`: whether native controls paint their default parts.
    /// Not inherited, so an authored container does not restyle nested controls.
    pub appearance: Appearance,
    /// CSS `user-select`. Not inherited (CSS Basic UI 4 § 6.1): the element
    /// the pointer pressed states the whole answer, and `auto` on a field,
    /// which is editable, selects its text even inside a panel that refuses
    /// selection.
    pub user_select: UserSelect,
    /// CSS `visibility`. Inherited: a `Hidden` element occupies layout space
    /// but paints nothing and is not hit-testable, while a `Visible` descendant
    /// of a hidden ancestor reveals itself.
    pub visibility: Visibility,
    /// CSS `cursor`. Inherited, so a shape an element asks for covers what it
    /// contains, and the element the pointer is over states the whole answer.
    pub cursor: Cursor,
    /// CSS `touch-action`. Not inherited: a gesture is permitted only where
    /// this element and every ancestor above it permit it, and routing
    /// intersects that chain when a gesture starts.
    pub touch_action: TouchAction,

    pub grid_template_columns: Vec<TrackComponent>,
    pub grid_template_rows: Vec<TrackComponent>,
    /// CSS `grid-column` and `grid-row`: where an item sits on each axis. Both
    /// edges are `auto` initially, which is what leaves an item to automatic
    /// placement instead of pinning every box into the grid's first cell.
    pub grid_column: GridLine,
    pub grid_row: GridLine,
    pub grid_column_placement: GridPlacementSpec,
    pub grid_row_placement: GridPlacementSpec,
    pub grid_template_areas: GridTemplateAreas,
    /// CSS `grid-auto-columns` and `grid-auto-rows`: the sizes of the tracks a
    /// grid creates for items that land outside its template. Never empty — the
    /// initial is the one-entry list `auto` — and the list cycles when more
    /// implicit tracks are created than it has entries.
    pub grid_auto_columns: Vec<TrackSize>,
    pub grid_auto_rows: Vec<TrackSize>,
    /// CSS `grid-auto-flow`: the axis automatic placement fills first and
    /// whether it backfills holes.
    pub grid_auto_flow: GridAutoFlow,

    pub position: Position,
    pub z_index: ZIndex,
    pub inset: Sides<LengthPercentageAuto>,

    /// CSS `transition-property`: what each transition this element declares
    /// moves. The list's length is how many transitions there are; empty is
    /// `none`, and the initial value is the one-entry list `all`.
    pub transition_property: Vec<TransitionTarget>,
    /// CSS `transition-duration` and `transition-delay`, in seconds: how long
    /// each declared movement takes, and how long it waits first. Never empty
    /// — the initial is the one-entry list `0s` — and both cycle when they are
    /// shorter than the property list.
    pub transition_duration: Vec<f32>,
    pub transition_delay: Vec<f32>,
    /// CSS `transition-timing-function`: how each declared movement is paced.
    /// Never empty, and cycled the same way.
    pub transition_timing_function: Vec<Ease>,

    /// CSS `animation-name`: which `@keyframes` rule each animation this
    /// element declares runs, with `None` for the `none` keyword. The list's
    /// length is how many animations there are, and an entry naming nothing
    /// holds its place in the other seven without running anything - which is
    /// what the one-entry initial value `none` is.
    pub animation_name: Vec<Option<String>>,
    /// CSS `animation-duration` and `animation-delay`, in seconds: how long one
    /// run of each animation takes, and how long it waits first. Read at the
    /// index of the `animation-name` entry they belong to, cycling when they
    /// are shorter.
    pub animation_duration: Vec<f32>,
    pub animation_delay: Vec<f32>,
    /// CSS `animation-iteration-count`, `animation-direction`,
    /// `animation-fill-mode` and `animation-play-state`, cycled the same way.
    pub animation_iteration_count: Vec<IterationCount>,
    pub animation_direction: Vec<PlaybackDirection>,
    pub animation_fill_mode: Vec<FillMode>,
    pub animation_play_state: Vec<PlayState>,
    /// CSS `animation-timing-function`: the pacing each animation gives a key
    /// that states none of its own.
    pub animation_timing_function: Vec<Ease>,
    pub background_image: Vec<BackgroundImage>,
    pub background_size: Vec<BackgroundSize>,
    pub background_position: Vec<BackgroundPosition>,
    pub background_repeat: Vec<BackgroundRepeat>,
    /// Which box each background layer's positioning area resolves against.
    pub background_origin: Vec<BackgroundBox>,
    /// Which box each background layer (and bottom-layer background colour)
    /// paints inside.
    pub background_clip: Vec<BackgroundBox>,
    /// How a replaced element's own image is sized inside its box, and where
    /// the sized image sits. Meaningless on an element that presents no image
    /// of its own, exactly as in CSS.
    pub object_fit: UiObjectFit,
    pub object_position: BackgroundPosition,
    /// How every image this element paints -- background, replaced content and
    /// border image alike -- is filtered when it is not drawn at its own pixel
    /// size.
    pub image_rendering: UiImageSampler,
    pub box_shadow: Vec<BoxShadow>,
    /// CSS `border-image` (nine-slice). `source` empty when unset.
    pub border_image: BorderImage,

    /// What this style's box holds, when the style is a derived box's. An
    /// element's own style always computes `None`: `content` is a pseudo
    /// element's property, and a derived box exists exactly while it is not
    /// `None`.
    pub content: GeneratedContent,
    /// CSS `outline-width`, in pixels: how thick the outline is drawn. An
    /// outline is drawn outside the border box and takes no space, so this is
    /// the one width in the box model that layout never reads.
    pub outline_width: f32,
    /// CSS `outline-color`: what the outline is drawn in, `currentcolor` by
    /// default so a focus ring follows the text it rings.
    pub outline_color: ColorOrCurrent,
    /// CSS `outline-style`: how the outline is drawn, and whether it is.
    pub outline_style: OutlineStyle,
    /// CSS `outline-offset`, in pixels: how far outside the border box the
    /// outline sits. Negative pulls it back over the box's own edge.
    pub outline_offset: f32,

    /// CSS `transform`: the operations this box's whole subtree is mapped by,
    /// in the order they were written. A transform never moves a box in the
    /// layout tree, so nothing here is laid out; the subtree is mapped once it
    /// has been.
    pub transform: TransformList,

    /// CSS `transform-origin`: the point this box's transform turns, scales
    /// and skews about. Percentages are of the box's own border box, so the
    /// point is only known once the box has been laid out.
    pub transform_origin: TransformOrigin,

    /// CSS `translate`, `scale` and `rotate`: the three operations
    /// [`Self::transform`] writes as a list, each as a property of its own.
    /// They compose ahead of the list, in the order CSS states them.
    pub translate: Translate,
    pub scale: Scale,
    pub rotate: Angle,

    /// CSS `perspective`: the eye this box's children are seen from, and so
    /// how far a child tilted out of the plane foreshortens. It changes how
    /// the children are drawn, not the box itself.
    pub perspective: Perspective,
    /// CSS `perspective-origin`: where over the box that eye stands, as a
    /// fraction of its own border box.
    pub perspective_origin: TransformOrigin,
    /// CSS `backface-visibility`: whether this box, and everything inside it,
    /// is drawn and hit while its back faces the viewer.
    pub backface_visibility: BackfaceVisibility,
    /// CSS `hit-test-alpha`: how opaque the image this element shows has to be
    /// under the pointer for the pointer to hit it. Zero hits the whole box.
    pub hit_test_alpha: f32,

    /// CSS `clip-path`: the shape this box and everything inside it is cut to.
    /// Layout never reads it, so a clipped box takes exactly the room it would
    /// have taken uncut.
    pub clip_path: ClipPath,

    /// CSS `mask-image`: the image whose channel says how much of this box and
    /// everything inside it reaches the screen, `none` when it is unmasked.
    /// Layout never reads it, so a masked box takes exactly the room it would
    /// have taken unmasked.
    pub mask_image: BackgroundImage,
    /// CSS `mask-mode`: which channel of that image is read.
    pub mask_mode: MaskMode,
    pub mask_origin: BackgroundBox,
    pub mask_clip: MaskClip,
    pub mask_size: BackgroundSize,
    pub mask_position: BackgroundPosition,
    pub mask_repeat: BackgroundRepeat,

    pub scrollbar_width: ScrollbarWidth,
    pub scrollbar_color: ScrollbarColors,
    pub scrollbar_gutter: ScrollbarGutter,
    pub scroll_behavior: ScrollBehavior,
    pub scroll_snap_type: ScrollSnapType,
    pub scroll_snap_align: ScrollSnapAlign,
    pub scroll_snap_stop: ScrollSnapStop,
    pub scroll_padding: Sides<LengthPercentageAuto>,
    pub scroll_margin: Sides<f32>,
    pub table_layout: TableLayout,
    pub border_collapse: BorderCollapse,
    /// Horizontal and vertical `border-spacing`, in pixels.
    pub border_spacing: [f32; 2],
    pub caption_side: CaptionSide,
    pub empty_cells: EmptyCells,
    pub overflow_anchor: OverflowAnchor,
    pub anchor_name: AnchorName,
    pub position_anchor: PositionAnchor,
    pub position_area: PositionArea,
    pub position_try_fallbacks: PositionTryFallbacks,
    pub interest_delay_start: InterestDelay,
    pub interest_delay_end: InterestDelay,
    pub nav_up: NavTarget,
    pub nav_right: NavTarget,
    pub nav_down: NavTarget,
    pub nav_left: NavTarget,
    pub isolation: Isolation,

    /// CSS `fill`: the colour that paints the inside of a drawn path,
    /// `black` until `none` or another colour is given.
    pub fill: SvgPaint,
    /// CSS `fill-rule`: how a drawn path decides which points it encloses.
    pub fill_rule: UiFillRule,
    /// CSS `stroke`: the colour that paints the outline of a drawn path,
    /// `none` until one is given.
    pub stroke: SvgPaint,
    /// CSS `stroke-linecap`: how open endpoints of a stroked path are capped.
    pub stroke_linecap: StrokeLinecap,
    /// CSS `stroke-linejoin`: how corners of a stroked path are joined.
    pub stroke_linejoin: StrokeLinejoin,

    /// CSS `filter`: what this box's drawn subtree is passed through before it
    /// reaches the screen. Layout never reads it, so a blurred box takes
    /// exactly the room it would have taken sharp even though its ink spreads
    /// well outside it.
    pub filter: FilterList,
    pub backdrop_filter: FilterList,
    /// CSS `mix-blend-mode`: how this box's drawn subtree, filtered and
    /// masked, is laid onto what lies beneath it.
    pub mix_blend_mode: UiBlendMode,
    /// CSS `material`: optional custom material asset applied to this element.
    pub material: MaterialSource,
    /// CSS `material-*`: authored custom material property overrides.
    pub material_properties: MaterialPropertyMap,
    /// CSS `-acacia-audio-cue-*`: declarative per-event, per-phase audio cues and volume multiplier.
    pub audio_cues: AudioCues,

    /// The custom properties in scope on this element: what it inherited, with
    /// the ones it declares itself resolved on top. Its children inherit this
    /// whole environment, and share the very same one until an element
    /// declares a custom property of its own.
    pub custom_properties: Arc<CustomProperties>,
    /// The custom properties this element's own winning declarations read, and
    /// the ones it declares. A change to a custom property restyles the
    /// elements that read it and nothing else.
    pub custom_dependencies: Arc<CustomDependencies>,
    /// The document root's computed font size, which every `rem` written under
    /// it is a multiple of. Inherited whole, so an element resolves `rem`
    /// without walking up to the root.
    pub root_font_size: f32,
    /// The document root's computed line height in pixels, which every `rlh`
    /// written under it is a multiple of. Inherited whole like
    /// `root_font_size`.
    pub root_line_height: f32,
    /// The language of this element's content: the nearest `lang` attribute
    /// at or above it, as written, inherited whole like `root_font_size`.
    /// `None` when no element above states one, or the nearest says
    /// `lang=""`, which marks the language unknown. Text preparation reads it.
    pub language: Option<Arc<str>>,
    /// The element-dependent units this element's own winning declarations
    /// were read with. A change to what one of them is worth restyles the
    /// elements whose values used it and nothing else.
    pub unit_dependencies: UnitDependencies,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            display: Display::Inline,
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::FlexStart,
            justify_items: AlignItems::Normal,
            justify_self: None,
            align_items: AlignItems::Stretch,
            align_self: None,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: LengthPercentageAuto::Auto,
            flex_wrap: FlexWrap::NoWrap,
            align_content: AlignContent::Normal,
            float: Float::None,
            clear: Clear::None,
            vertical_align: VerticalAlign::Baseline,
            box_decoration_break: BoxDecorationBreak::Slice,
            row_gap: LengthPercentage::Px(0.0),
            column_gap: LengthPercentage::Px(0.0),
            order: 0,

            width: LengthPercentageAuto::Auto,
            height: LengthPercentageAuto::Auto,
            min_width: LengthPercentageAuto::Auto,
            max_width: LengthPercentageAuto::None,
            min_height: LengthPercentageAuto::Auto,
            max_height: LengthPercentageAuto::None,
            box_sizing: BoxSizing::ContentBox,
            contain_intrinsic_block_size: ContainIntrinsicBlockSize::None,
            aspect_ratio: None,

            margin: Sides::all(LengthPercentageAuto::Px(0.0)),
            padding: Sides::all(LengthPercentage::Px(0.0)),
            border_width: Sides::all(LengthPercentage::Px(3.0)),
            border_style: Sides::all(BorderStyle::None),

            color: Color::BLACK,
            accent_color: AutoColor::Auto,
            background_color: Color::CLEAR,
            border_color: Sides::all(Color::BLACK),
            border_color_current: Sides::all(true),
            border_radius: Corners::all(LengthPercentage::Px(0.0)),
            border_radius_y: Corners::all(LengthPercentage::Px(0.0)),

            opacity: 1.0,

            font_family: String::from("sans-serif"),
            font_size: 16.0,
            font_weight: 400,
            font_style: FontStyle::Normal,
            line_height: LineHeight::Normal,
            letter_spacing: TextSpacing::Normal,
            word_spacing: TextSpacing::Normal,

            text_align: TextAlign::Left,
            text_align_spec: TextAlignSpec::Start,
            white_space: WhiteSpace::Normal,
            overflow_wrap: OverflowWrap::Normal,
            word_break: WordBreak::Normal,
            text_overflow: TextOverflow::Clip,
            text_decoration_line: TextDecorationLine::NONE,
            text_decoration_color: ColorOrCurrent::CurrentColor,
            text_decoration_thickness: TextDecorationThickness::Auto,
            text_decoration_style: TextDecorationStyle::Solid,
            text_indent: LengthPercentage::Px(0.0),
            text_underline_offset: LengthPercentageAuto::Auto,
            text_decoration_skip_ink: TextDecorationSkipInk::Auto,
            list_style_type: ListStyleType::Disc,
            list_style_position: ListStylePosition::Outside,
            direction: Direction::Ltr,
            unicode_bidi: UnicodeBidi::Normal,
            text_transform: TextTransform::None,
            text_stroke_width: 0.0,
            text_stroke_color: ColorOrCurrent::CurrentColor,
            text_fill_color: ColorOrCurrent::CurrentColor,
            text_shadow: TextShadow::None,
            text_fit: TextFit::None,
            text_rendering: TextRendering::Auto,
            overflow_x: Overflow::Visible,
            overflow_y: Overflow::Visible,
            overscroll_behavior_x: Overscroll::Auto,
            overscroll_behavior_y: Overscroll::Auto,
            acacia_scrollbar_step: ScrollbarLength::Auto,
            acacia_scrollbar_track_press: ScrollbarTrackPress::Page,
            acacia_scrollbar_glyph_radius: ScrollbarLength::Auto,
            container_type: ContainerType::Normal,
            container_name: None,
            pointer_events: PointerEvents::Auto,
            appearance: Appearance::None,
            user_select: UserSelect::Auto,
            visibility: Visibility::Visible,
            cursor: Cursor::Auto,
            touch_action: TouchAction::Auto,

            grid_template_columns: Vec::new(),
            grid_template_rows: Vec::new(),
            grid_column: GridLine { start: None, end: None },
            grid_row: GridLine { start: None, end: None },
            grid_column_placement: GridPlacementSpec::default(),
            grid_row_placement: GridPlacementSpec::default(),
            grid_template_areas: GridTemplateAreas::default(),
            grid_auto_columns: vec![TrackSize::single(TrackBreadth::Auto)],
            grid_auto_rows: vec![TrackSize::single(TrackBreadth::Auto)],
            grid_auto_flow: GridAutoFlow::Row,

            position: Position::Static,
            z_index: ZIndex::Auto,
            inset: Sides::all(LengthPercentageAuto::Auto),

            transition_property: vec![TransitionTarget::All],
            transition_duration: vec![0.0],
            transition_delay: vec![0.0],
            transition_timing_function: vec![Ease::EASE],
            animation_name: vec![None],
            animation_duration: vec![0.0],
            animation_delay: vec![0.0],
            animation_iteration_count: vec![IterationCount::Finite(1.0)],
            animation_direction: vec![PlaybackDirection::Normal],
            animation_fill_mode: vec![FillMode::None],
            animation_play_state: vec![PlayState::Running],
            animation_timing_function: vec![Ease::EASE],
            background_image: vec![BackgroundImage::None],
            background_size: vec![BackgroundSize::default()],
            background_position: vec![BackgroundPosition::default()],
            background_repeat: vec![BackgroundRepeat::default()],
            background_origin: vec![BackgroundBox::PaddingBox],
            background_clip: vec![BackgroundBox::default()],
            object_fit: UiObjectFit::default(),
            object_position: BackgroundPosition::CENTER,
            image_rendering: UiImageSampler::default(),
            box_shadow: Vec::new(),
            border_image: BorderImage::default(),

            content: GeneratedContent::Normal,
            outline_width: 3.0,
            outline_color: ColorOrCurrent::CurrentColor,
            outline_style: OutlineStyle::None,
            outline_offset: 0.0,
            transform: TransformList::NONE,
            transform_origin: TransformOrigin::default(),
            translate: Translate::default(),
            scale: Scale::default(),
            rotate: Angle::ZERO,
            perspective: Perspective::None,
            perspective_origin: TransformOrigin::default(),
            backface_visibility: BackfaceVisibility::Visible,
            hit_test_alpha: 0.0,
            clip_path: ClipPath::None,
            mask_image: BackgroundImage::None,
            mask_mode: MaskMode::default(),
            mask_origin: BackgroundBox::BorderBox,
            mask_clip: MaskClip::BorderBox,
            mask_size: BackgroundSize::default(),
            mask_position: BackgroundPosition::default(),
            mask_repeat: BackgroundRepeat::default(),
            scrollbar_width: ScrollbarWidth::Auto,
            scrollbar_color: ScrollbarColors::Auto,
            scrollbar_gutter: ScrollbarGutter::Auto,
            scroll_behavior: ScrollBehavior::Auto,
            scroll_snap_type: ScrollSnapType::None,
            scroll_snap_align: ScrollSnapAlign::default(),
            scroll_snap_stop: ScrollSnapStop::Normal,
            scroll_padding: Sides::all(LengthPercentageAuto::Auto),
            scroll_margin: Sides::all(0.0),
            table_layout: TableLayout::Auto,
            border_collapse: BorderCollapse::Separate,
            border_spacing: [0.0, 0.0],
            caption_side: CaptionSide::Top,
            empty_cells: EmptyCells::Show,
            overflow_anchor: OverflowAnchor::Auto,
            anchor_name: AnchorName::default(),
            position_anchor: PositionAnchor::Auto,
            position_area: PositionArea::None,
            position_try_fallbacks: PositionTryFallbacks::NONE,
            interest_delay_start: InterestDelay::Normal,
            interest_delay_end: InterestDelay::Normal,
            nav_up: NavTarget::Auto,
            nav_right: NavTarget::Auto,
            nav_down: NavTarget::Auto,
            nav_left: NavTarget::Auto,
            isolation: Isolation::Auto,
            fill: SvgPaint::Color(Color::BLACK),
            fill_rule: UiFillRule::default(),
            stroke: SvgPaint::None,
            stroke_linecap: StrokeLinecap::default(),
            stroke_linejoin: StrokeLinejoin::default(),
            filter: FilterList::NONE,
            backdrop_filter: FilterList::NONE,
            mix_blend_mode: UiBlendMode::Normal,
            material: MaterialSource::None,
            material_properties: MaterialPropertyMap::new(),
            audio_cues: AudioCues::default(),
            custom_properties: CustomProperties::none(),
            custom_dependencies: CustomDependencies::none(),
            root_font_size: INITIAL_FONT_SIZE,
            root_line_height: crate::units::initial_line_height(),
            language: None,
            unit_dependencies: UnitDependencies::default(),
        }
    }
}

impl ComputedStyle {
    /// Initial values with only the inheriting longhands copied from `parent`.
    ///
    /// Which longhands inherit is stated once, on the registry rows; this is
    /// the same inheritance the cascade applies to an element. Anonymous text
    /// nodes use it directly because selectors apply to elements, while their
    /// text inherits the surrounding element's text and interaction values.
    pub fn inherited_from(parent: &Self) -> Self {
        crate::property::registry::inherited_from(parent)
    }

    /// What this box does with the content that overflows it, on both axes.
    ///
    /// The authored axes pair up before anything reads them, so clipping,
    /// scroll extents, wheel routing and hit testing all derive from this one
    /// answer rather than from the two fields separately.
    pub fn overflow(&self) -> OverflowAxes {
        OverflowAxes::used(self.overflow_x, self.overflow_y)
    }

    /// Zero computed border widths on sides whose `border-*-style` is `none`
    /// or `hidden` (CSS Backgrounds and Borders 3 § 3.3) and `outline_width`
    /// when `outline_style` is `none` (CSS Basic UI 4 § 3.2).
    pub(crate) fn collapse_unstyled_line_widths(&mut self) {
        if !self.border_style.top.draws() {
            self.border_width.top = LengthPercentage::Px(0.0);
        }
        if !self.border_style.right.draws() {
            self.border_width.right = LengthPercentage::Px(0.0);
        }
        if !self.border_style.bottom.draws() {
            self.border_width.bottom = LengthPercentage::Px(0.0);
        }
        if !self.border_style.left.draws() {
            self.border_width.left = LengthPercentage::Px(0.0);
        }
        if self.outline_style == OutlineStyle::None {
            self.outline_width = 0.0;
        }
    }

    /// Resolve any border sides still tracking `currentcolor` to `self.color`.
    pub(crate) fn sync_current_border_colors(&mut self) {
        if self.border_color_current.top {
            self.border_color.top = self.color;
        }
        if self.border_color_current.right {
            self.border_color.right = self.color;
        }
        if self.border_color_current.bottom {
            self.border_color.bottom = self.color;
        }
        if self.border_color_current.left {
            self.border_color.left = self.color;
        }
    }

    /// Propagate ancestor box text decorations onto a DOM text node or in-flow
    /// element per CSS Text Decoration §3.
    pub fn propagate_text_decoration_from(&mut self, parent: &Self, has_own_line: bool) {
        if parent.text_decoration_line.is_none() {
            return;
        }
        self.text_decoration_line.underline |= parent.text_decoration_line.underline;
        self.text_decoration_line.overline |= parent.text_decoration_line.overline;
        self.text_decoration_line.line_through |= parent.text_decoration_line.line_through;
        if !has_own_line {
            let resolved = parent.text_decoration_color.resolve(parent.color);
            self.text_decoration_color = ColorOrCurrent::Color(resolved);
            self.text_decoration_style = parent.text_decoration_style;
            self.text_decoration_thickness = parent.text_decoration_thickness;
        }
    }
}
