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
/// carries those conditions the same way: as the canonical text each condition
/// writes itself as, read back by the same parser that read the authored
/// prelude.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledStyleRule {
    /// The rule's selector, in canonical form.
    pub selector: CompiledStringId,
    /// The selector's specificity.
    pub specificity: u32,
    /// The rule's position in the document's authored order.
    pub order: u32,
    /// The media condition the rule was written under, in canonical form, or
    /// `None` for a rule that applies to every surface.
    pub condition: Option<CompiledStringId>,
    /// The container conditions the rule was written under, outermost first,
    /// in canonical form. Empty for a rule written under no `@container`.
    #[serde(default)]
    pub containers: Vec<CompiledStringId>,
    /// The rule's declarations, in authored order.
    pub declarations: Vec<CompiledDeclaration>,
}
