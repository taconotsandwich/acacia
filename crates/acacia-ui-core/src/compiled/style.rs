//! Compiled style: normalized declarations and the selectors that carry them.

use acacia_ui_style::CssProperty;
use serde::{Deserialize, Serialize};

use crate::compiled::strings::CompiledStringId;

/// One normalized declaration.
///
/// The value is the parsed [`CssProperty`], not the authored text: a compiled
/// document never carries a declaration a consumer would have to parse, and a
/// declaration the style parser rejects never reaches one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledDeclaration {
    /// The longhand and its value.
    pub property: CssProperty,
    /// Whether the author marked it `!important`.
    pub important: bool,
}

/// One compiled style rule.
///
/// Rules keep their authored order and carry the specificity the compiler
/// computed, so the cascade orders them without recomputing anything. The
/// selector is stored in canonical form, which is what the matcher reads when
/// the document is loaded.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledStyleRule {
    /// The rule's selector, in canonical form.
    pub selector: CompiledStringId,
    /// The selector's specificity.
    pub specificity: u32,
    /// The rule's position in the document's authored order.
    pub order: u32,
    /// The rule's declarations, in authored order.
    pub declarations: Vec<CompiledDeclaration>,
}
