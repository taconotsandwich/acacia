//! Compiled style: normalized declarations and the selectors that carry them.

use serde::{Deserialize, Serialize};

use crate::compiled::strings::CompiledStringId;

/// One normalized declaration: the longhand it sets, the component values the
/// author wrote for it, and where they were written.
///
/// A compiled document stores the declarations the style parser produced, as
/// they are. It is the same specified value the runtime cascade consumes, so
/// nothing re-reads a declaration on the way in and a declaration the style
/// parser rejects never reaches one.
pub type CompiledDeclaration = acacia_ui_style::Declaration;

/// One compiled style rule.
///
/// Rules keep their authored order and carry the specificity the compiler
/// computed, so the cascade orders them without recomputing anything. The
/// selector is stored in canonical form, which is what the matcher reads when
/// the document is loaded, and a rule written under `@media` or `@container`
/// carries their compiled question trees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledStyleRule {
    /// The rule's selector, in canonical form.
    pub selector: acacia_ui_style::CanonicalSelector,
    /// The rule's position in the document's authored order.
    pub order: u32,
    /// The media condition the rule was written under, in canonical form, or
    /// `None` for a rule that applies to every surface.
    pub condition: Option<acacia_ui_style::MediaCondition>,
    /// The container conditions the rule was written under, outermost first,
    /// in canonical form. Empty for a rule written under no `@container`.
    pub containers: Vec<acacia_ui_style::ContainerCondition>,
    /// The rule's declarations, in authored order.
    pub declarations: Vec<CompiledDeclaration>,
}

/// One compiled `@keyframes` rule.
///
/// The blocks keep their authored order and their declarations are the ones the
/// style parser produced, exactly as a style rule's are: a compiled keyframe is
/// the authored one with its name interned, not a re-reading of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledKeyframes {
    /// The name `animation-name` matches against.
    pub name: CompiledStringId,
    /// The blocks the rule holds, in authored order.
    pub blocks: Vec<CompiledKeyframeBlock>,
}

/// One block of a compiled `@keyframes` rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledKeyframeBlock {
    /// Where in a run the block was written, from 0 to 1.
    pub offsets: Vec<f32>,
    /// The block's declarations, in authored order.
    pub declarations: Vec<CompiledDeclaration>,
}

/// One compiled `@font-face` rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledFontFace {
    /// Authored family name (`font-family`).
    pub family: CompiledStringId,
    /// Rebased resource URL (`src: url(...)`).
    pub src: CompiledStringId,
    /// CSS font weight (`100..=1000`), defaulting to `400`.
    pub weight: u16,
    /// CSS font style (`normal`, `italic`, `oblique`), defaulting to `Normal`.
    pub style: acacia_ui_style::FontStyle,
}

/// One `<link rel="stylesheet">`, at its place in the cascade.
///
/// A linked sheet stays a separate asset, but it cascades where it was
/// written, the way a browser applies a document's sheets in tree order. The
/// counts say where that is: how many inline rules, `@keyframes` and
/// `@font-face` rules precede the link in tree order, so the inline styles
/// after the link outrank its rules at equal specificity and the ones before
/// it do not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledStylesheetLink {
    /// The linked sheet's `href`, rebased onto the entry document.
    pub href: CompiledStringId,
    /// How many of the document's rules precede the link.
    pub rules: u32,
    /// How many of the document's `@keyframes` rules precede the link.
    pub keyframes: u32,
    /// How many of the document's `@font-face` rules precede the link.
    pub font_faces: u32,
}
