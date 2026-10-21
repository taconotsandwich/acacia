mod atoms;
mod authored;
mod canonical;
mod compile;
mod format;
mod matching;
mod state_name;

use crate::pseudo::PseudoState;
use crate::specified::Declaration;
use acacia_ui_api::UiStateId;
pub use atoms::{AcaciaSelector, AtomIdent, AtomNs, AttrValue};
pub use authored::{PseudoClass, PseudoElement, SelectorParser};
pub use canonical::CanonicalSelector;
pub(crate) use canonical::SelectorKey;
pub(crate) use compile::parse_selectors;
use cssparser::{Parser, ParserInput};
pub use matching::StateReach;

/// Trait providing read-only DOM tree access for CSS selector matching.
///
/// Implementations supply per-node metadata (tag, id, classes, pseudo state)
/// and structural information (parent, children) so that the `selectors` crate
/// can evaluate descendant, child, and sibling combinators.
pub trait DomAccess {
    fn tag(&self, idx: u32) -> &str;
    fn id(&self, idx: u32) -> Option<&str>;
    fn classes(&self, idx: u32) -> &[String];
    fn pseudo_state(&self, idx: u32) -> PseudoState;
    fn parent_idx(&self, idx: u32) -> Option<u32>;
    /// Number of element children. Text nodes are deliberately excluded from
    /// selector sibling and structural-pseudo calculations.
    fn child_count(&self, idx: u32) -> usize;
    /// Element child at `position`, excluding intervening text nodes.
    fn child_at(&self, idx: u32, position: usize) -> Option<u32>;

    /// Whether the node has any element or text content. This is distinct from
    /// `child_count` because CSS `:empty` treats text as content even though
    /// text does not participate in element sibling selectors.
    fn has_content(&self, idx: u32) -> bool {
        self.child_count(idx) != 0
    }

    fn attribute(&self, _idx: u32, _name: &str) -> Option<&str> {
        None
    }

    /// The value the document gave this attribute, ignoring anything a runtime
    /// surface has written over it.
    ///
    /// This is what `content: attr(name)` reads. Keeping it separate from
    /// [`Self::attribute`] is what stops a derived box from becoming a channel
    /// for arbitrary runtime writes: a selector asks what an element is now,
    /// while a box's content is settled by the document that derived it.
    /// Defaults to nothing, so a tree that carries no authored attributes
    /// resolves every `attr()` to the empty string.
    fn authored_attribute(&self, _idx: u32, _name: &str) -> Option<&str> {
        None
    }

    /// The element's `style` attribute, already parsed. A compiled document
    /// carries declarations, never the authored text, so nothing downstream of
    /// the compiler parses an inline style again.
    fn inline_declarations(&self, _idx: u32) -> &[Declaration] {
        &[]
    }

    /// The element's runtime style overrides, already parsed. A presentation
    /// mutation is written once and read on every resolve, so it reaches the
    /// cascade as the declarations it wrote rather than as text to parse again.
    fn presentation_declarations(&self, _idx: u32) -> &[Declaration] {
        &[]
    }

    /// Whether the node's runtime control state is checked, surfacing the
    /// `DomNode::is_checked` accessor to the `:checked` selector. Defaults to
    /// `false` for nodes that carry no checkable control state.
    fn is_checked(&self, _idx: u32) -> bool {
        false
    }

    /// Whether the node's control is disabled, surfacing `DomNode::is_disabled`
    /// to the `:disabled` selector. Defaults to `false`.
    fn is_disabled(&self, _idx: u32) -> bool {
        false
    }

    /// Whether one custom presentation state is set on the node, answering the
    /// `:state()` selector. The state is the identifier
    /// [`crate::custom_state::intern_custom_state`] handed out for the name the
    /// author wrote, which is the same identifier the surface that set the
    /// state was given. Defaults to `false` for a tree that carries no
    /// runtime state.
    fn has_custom_state(&self, _idx: u32, _state: UiStateId) -> bool {
        false
    }

    /// Whether the node's control is neither on nor off, answering
    /// `:indeterminate`. A checkbox left in the mixed state is not checked and
    /// is not unchecked, so it is the one control state `:checked` and its
    /// negation both refuse. Defaults to `false`.
    fn is_indeterminate(&self, _idx: u32) -> bool {
        false
    }

    /// Whether the element is one of the records its parent has selected,
    /// answering `:selected`. What is selected is held by the element that
    /// selects, so this is a question about the parent that the child is the
    /// answer to. Defaults to `false`.
    fn is_selected(&self, _idx: u32) -> bool {
        false
    }

    /// Whether the field is showing its placeholder rather than text it holds,
    /// answering `:placeholder-shown`. The hint is derived per frame and never
    /// enters the document, so nothing but the runtime can answer this.
    /// Defaults to `false`.
    fn is_placeholder_shown(&self, _idx: u32) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectorMatch {
    pub specificity: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unsupported selector `{selector}`")]
pub struct SelectorMatchError {
    selector: String,
}

pub fn parse_selector_list(
    selector_text: &str,
) -> Result<Vec<CanonicalSelector>, SelectorMatchError> {
    let mut input = ParserInput::new(selector_text);
    let mut parser = Parser::new(&mut input);
    let selectors = parse_selectors(&mut parser).map_err(|_| SelectorMatchError {
        selector: selector_text.to_owned(),
    })?;
    parser.expect_exhausted().map_err(|_| SelectorMatchError {
        selector: selector_text.to_owned(),
    })?;
    Ok(selectors)
}

pub fn match_selector_text(
    dom: &dyn DomAccess,
    node_index: u32,
    selector_text: &str,
) -> Result<Option<SelectorMatch>, SelectorMatchError> {
    Ok(parse_selector_list(selector_text)?
        .iter()
        .filter(|selector| selector.matches(dom, node_index))
        .map(CanonicalSelector::specificity)
        .max()
        .map(|specificity| SelectorMatch { specificity }))
}
