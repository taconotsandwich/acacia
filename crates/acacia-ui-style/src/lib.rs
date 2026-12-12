#![forbid(unsafe_code)]

pub mod animation;
pub mod authoring;
pub mod calc;
pub mod cascade;
pub mod computed;
pub mod custom;
pub mod custom_state;
pub mod dimension;
pub mod env;
pub mod font_face;
mod important;
pub mod keyframes;
pub mod media;
pub mod parser;
mod style_rules;
pub use style_rules::StyleRules;
pub mod property;
pub mod pseudo;
pub mod range_class;
pub mod selector;
pub mod specified;
pub mod transform;
pub mod transition;
pub mod units;

pub use acacia_ui_api::{UiPropertyId, UiStateId};
pub use animation::{AnimationTarget, Composited, Sample, Segment, interpolate};
pub use authoring::{
    STYLE_AUTHORING_OWNER, STYLE_AUTHORING_SCHEMA_VERSION, keyword_identity, keyword_spellings,
    style_authoring_fragment,
};
pub use calc::{CalcId, LengthCalc};
pub use cascade::{
    StructuralMatches, StyleContext, StyleResolver, any_rule_targets, blockify_display, condition_flip_readers,
    container_flip_readers, state_flip_reach, structural_matches,
};
pub use computed::ComputedStyle;
pub use custom::{CustomDependencies, CustomProperties};
pub use custom_state::{custom_state_id, custom_state_name, intern_custom_state};
pub use dimension::{Angle, parse_angle, parse_time};
pub use env::EnvError;
pub use font_face::FontFaceRule;
pub use important::has_important_author_declaration;
pub use keyframes::{Animation, KeyframeBlock, KeyframesRule, animations};
pub use media::container::{ContainerBox, ContainerCondition, QueryContainers};
pub use media::{ColorScheme, HoverKind, MediaCondition, MediaEnvironment, MediaFacts, PointerPrecision};
pub use parser::color::{WideColor, parse_wide_color};
pub use parser::{
    CssDiagnostic, CssDropReason, CssLocation, StyleParseError, StyleRule, Stylesheet, parse_container_condition,
    parse_inline_style, parse_inline_style_with_diagnostics, parse_media_condition, parse_style_rule, parse_stylesheet,
    parse_stylesheet_with_diagnostics, rebase_css_urls,
};
pub use property::registry::{
    UI_PROPERTY_BLOCKS, UiDamage, UiEditorControl, UiInterpolation, UiPropertyBlock, UiPropertyDescriptor,
    UiPropertyParseError, damage_between, descriptor, descriptor_by_name, descriptor_of, is_shorthand,
    longhand_css_name, longhand_id, longhands, shorthand_css_names, shorthand_longhands,
};
pub use property::{
    AUDIO_CUE_SLOTS, AUDIO_CUE_VOLUME_PROPERTY, AlignContent, AlignItems, AnchorName, Appearance, AudioCue,
    AudioCueSlot, AudioCueSlotMeta, AudioCues, AutoColor, BackgroundBox, BackgroundImage, BackgroundPosition,
    BackgroundPositionAxis, BackgroundRepeat, BackgroundSize, BackgroundSizeValue, BorderCollapse, BorderImage,
    BorderImageSliceValue, BorderImageWidthValue, BorderStyle, BoxDecorationBreak, BoxShadow, BoxSizing, CaptionSide,
    Clear, ClipPath, ColorOrCurrent, ContainIntrinsicBlockSize, ContainerType, CornerRadius, Corners, CssProperty,
    Cursor, CursorImage, Direction, Display, DropShadow, EmptyCells, FillMode, FilterList, FilterOp, FlexDirection,
    FlexWrap, Float, FontStyle, GeneratedContent, GeneratedContentPart, Gradient, GradientColorSpace, GradientGeometry,
    GradientStop, GridAutoFlow, GridEdge, GridLine, GridPlacementSpec, GridTemplateAreas, HueInterpolation,
    InterestDelay, Isolation, IterationCount, JustifyContent, LengthPercentage, LengthPercentageAuto, LineHeight,
    LinearDirection, ListStylePosition, ListStyleType, MaskClip, MaskMode, MaterialSource, NavTarget, OutlineStyle,
    Overflow, OverflowAnchor, OverflowAxes, OverflowWrap, Overscroll, PlayState, PlaybackDirection, PointerEvents,
    Position, PositionAlignment, PositionAnchor, PositionArea, PositionSide, PositionTryFallbacks, ScrollBehavior,
    ScrollSnapAlign, ScrollSnapAlignValue, ScrollSnapAxis, ScrollSnapStop, ScrollSnapStrictness, ScrollSnapType,
    ScrollbarColors, ScrollbarGutter, ScrollbarLength, ScrollbarTrackPress, ScrollbarWidth, ShapeRadius, Sides,
    StrokeLinecap, StrokeLinejoin, SvgPaint, TableLayout, TextAlign, TextAlignSpec, TextDecorationLine,
    TextDecorationSkipInk, TextDecorationStyle, TextDecorationThickness, TextFit, TextFitMethod, TextOverflow,
    TextRendering, TextShadow, TextSpacing, TextTransform, TouchAction, TouchActionPermissions, TrackBreadth,
    TrackComponent, TrackRepeat, TrackSize, UnicodeBidi, UserSelect, VerticalAlign, Visibility, WhiteSpace, WordBreak,
    ZIndex,
};
pub use pseudo::PseudoState;
pub use range_class::{RangeClass, RangeClassError};
pub use selector::{
    CanonicalSelector, DomAccess, PseudoElement, SelectorMatch, SelectorMatchError, StateReach, match_selector_text,
    parse_selector_list,
};
pub use specified::{
    ComputedValue, Declaration, DeclarationTarget, SpecifiedOrigin, SpecifiedValue, StyleDiagnostic, StyleRefusal,
};
pub use transform::{
    BackfaceVisibility, Perspective, Scale, Transform, TransformList, TransformOp, TransformOrigin, Translate,
};
pub use transition::{
    Transition, TransitionTarget, declares_movement, transition_for, transition_for_material, transitions,
};
pub use units::{Dependencies as UnitDependencies, INITIAL_FONT_SIZE, SafeArea, Side, Viewport};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
