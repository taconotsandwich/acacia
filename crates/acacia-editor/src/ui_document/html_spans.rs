//! Editing an authored document by the identities its elements carry.
//!
//! This is where an edit becomes meaningful: it resolves the `data-acacia-id`
//! an author's selection names, decides that a document's content goes in its
//! `<body>`, that text is a leaf's property, and what a duplicated subtree's
//! fresh identities are. The bytes themselves are somebody else's work: the
//! rewriter beside this module performs every splice and knows nothing about
//! any of this, so there is exactly one place that decides what an edit means
//! and exactly one that decides where it lands.
//!
//! Every edit ends the same way: the rewritten markup is compiled the way the
//! importer will ([`super::check`]), and accepted only if it still compiles.
//! That compile is the only judgement of the result -- there is no second
//! opinion here about what a document may say. An edit that fails, at either
//! step, returns an error and no bytes: the caller still holds the source it
//! passed in, whole.

use std::path::Path;

use std::collections::HashSet;

use acacia_ui_compiler::authored_element_is_void;

use super::rewrite::{self, Element, RewriteError, SourceTree};
use super::{LOCAL_ID_ATTRIBUTE, authoring::check};

/// Where an insertion sits relative to its target: the same three places the
/// rewriter splices into, named once.
pub use super::rewrite::InsertPosition;

#[derive(Debug, thiserror::Error)]
pub enum HtmlSpanError {
    #[error("failed to scan UI document markup: {0}")]
    Scan(String),
    #[error("UI element '{0}' was not found in the document")]
    MissingElement(String),
    #[error("could not locate the {span} span for UI element '{element}'")]
    UnlocatableSpan { element: String, span: &'static str },
    #[error("cannot set text on '{0}' because it contains child elements")]
    TextWithChildren(String),
    #[error("cannot move UI element '{0}' into itself or its own subtree")]
    MoveIntoOwnSubtree(String),
    #[error("'{0}' is not a valid HTML attribute name")]
    InvalidAttributeName(String),
    #[error("{op} produced a document the importer rejects: {reason}")]
    Validation { op: String, reason: String },
}

/// Set (or add) an attribute on the element identified by `element_id`.
///
/// An existing attribute keeps its quote style; its value span is replaced. A
/// missing attribute is inserted just before the open tag's closing `>`.
pub fn set_attribute(
    path: Option<&Path>,
    original: &str,
    element_id: &str,
    name: &str,
    value: &str,
) -> Result<String, HtmlSpanError> {
    let tree = scan(original)?;
    let element = require_element(&tree, element_id)?;
    let result = rewrite::set_attribute(original, element, name, value)
        .map_err(|err| on_element(err, element_id))?;
    validate(path, result, "set_attribute")
}

/// Remove an attribute from the element identified by `element_id`. A missing
/// attribute is a no-op that returns the original markup unchanged.
pub fn remove_attribute(
    path: Option<&Path>,
    original: &str,
    element_id: &str,
    name: &str,
) -> Result<String, HtmlSpanError> {
    let tree = scan(original)?;
    let element = require_element(&tree, element_id)?;
    let result = rewrite::remove_attribute(original, element, name)
        .map_err(|err| on_element(err, element_id))?;
    validate(path, result, "remove_attribute")
}

/// Replace the text content of a leaf element. Elements with child elements are
/// rejected: text is a leaf property in this document model.
pub fn set_text(
    path: Option<&Path>,
    original: &str,
    element_id: &str,
    text: &str,
) -> Result<String, HtmlSpanError> {
    let tree = scan(original)?;
    let element = require_element(&tree, element_id)?;
    if element.holds_elements() {
        return Err(HtmlSpanError::TextWithChildren(element_id.to_string()));
    }
    let result =
        rewrite::set_content(original, element, text).map_err(|err| on_element(err, element_id))?;
    validate(path, result, "set_text")
}

/// Insert `fragment` (well-formed element markup) relative to `target_id`. The
/// fragment is re-indented to sit correctly at the insertion point; everything
/// else stays byte-identical.
pub fn insert_element(
    path: Option<&Path>,
    original: &str,
    target_id: &str,
    position: InsertPosition,
    fragment: &str,
) -> Result<String, HtmlSpanError> {
    let tree = scan(original)?;
    let target = require_element(&tree, target_id)?;
    let result = rewrite::insert(original, target, position, fragment)
        .map_err(|err| on_element(err, target_id))?;
    validate(path, result, "insert_element")
}

/// Insert `fragment` as the last child of the document `<body>`. This is the
/// body-level counterpart of [`insert_element`] for authored elements that have
/// no parent element to anchor against; the `<body>` itself carries no
/// `data-acacia-id`, so it cannot be targeted by id.
pub fn insert_into_body(
    path: Option<&Path>,
    original: &str,
    fragment: &str,
) -> Result<String, HtmlSpanError> {
    let tree = scan(original)?;
    let body = tree
        .find_by_tag(BODY_ELEMENT)
        .ok_or_else(|| HtmlSpanError::MissingElement(BODY_ELEMENT.to_string()))?;
    let result = rewrite::insert(original, body, InsertPosition::Into, fragment)
        .map_err(|err| on_element(err, BODY_ELEMENT))?;
    validate(path, result, "insert_into_body")
}

/// Delete the element identified by `element_id`, including the leading
/// whitespace and trailing newline of its own line when it owns a line.
pub fn delete_element(
    path: Option<&Path>,
    original: &str,
    element_id: &str,
) -> Result<String, HtmlSpanError> {
    let tree = scan(original)?;
    let element = require_element(&tree, element_id)?;
    validate(path, rewrite::remove(original, element), "delete_element")
}

/// Move an element to a new position relative to `target_id`, re-indenting the
/// moved block only. Moving an element into itself or its own subtree is
/// rejected.
pub fn move_element(
    path: Option<&Path>,
    original: &str,
    element_id: &str,
    target_id: &str,
    position: InsertPosition,
) -> Result<String, HtmlSpanError> {
    let tree = scan(original)?;
    let source = require_element(&tree, element_id)?;
    let target = require_element(&tree, target_id)?;
    let result = rewrite::relocate(original, source, target, position)
        .map_err(|err| on_element(err, element_id))?;
    validate(path, result, "move_element")
}

/// Duplicate the element identified by `element_id`, inserting the copy as the
/// immediately following sibling of the original. Every element in the copied
/// subtree is re-stamped with a fresh `data-acacia-id`, unique against every id
/// already present in the document, so ids stay unique per document; the
/// original and everything outside the insertion point stay byte-identical.
/// Returns the rewritten markup and the copied root's fresh id.
pub fn duplicate_element(
    path: Option<&Path>,
    original: &str,
    element_id: &str,
) -> Result<(String, String), HtmlSpanError> {
    let tree = scan(original)?;
    let source = require_element(&tree, element_id)?;

    // The copy is the source block re-stamped before it re-enters the
    // document: an identity names one element, so a second copy of one is not
    // a document the project can import.
    let block = rewrite::block_of(original, source);
    let mut taken: HashSet<String> = tree
        .attribute_values(LOCAL_ID_ATTRIBUTE)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let mut root_id = None;
    let copy = scan(&block)?
        .rewrite_attribute_values(&block, LOCAL_ID_ATTRIBUTE, &mut |current| {
            let fresh = fresh_copy_id(current, &mut taken);
            root_id.get_or_insert_with(|| fresh.clone());
            fresh
        })
        .map_err(|err| on_element(err, element_id))?;
    let root_id = root_id.ok_or_else(|| HtmlSpanError::UnlocatableSpan {
        element: element_id.to_string(),
        span: LOCAL_ID_ATTRIBUTE,
    })?;

    let result = rewrite::insert(original, source, InsertPosition::After, &copy)
        .map_err(|err| on_element(err, element_id))?;
    Ok((validate(path, result, "duplicate_element")?, root_id))
}

/// The element holding what a document shows.
const BODY_ELEMENT: &str = "body";

/// Locate every element in `markup`, closing the tags the engine says HTML
/// closes at their own tag.
fn scan(markup: &str) -> Result<SourceTree, HtmlSpanError> {
    // A scan failure is about the document, not about any one element: nothing
    // has been located yet to name.
    SourceTree::scan(markup, authored_element_is_void).map_err(|err| on_element(err, ""))
}

fn require_element<'a>(
    tree: &'a SourceTree,
    element_id: &str,
) -> Result<&'a Element, HtmlSpanError> {
    tree.find_by_attribute(LOCAL_ID_ATTRIBUTE, element_id)
        .ok_or_else(|| HtmlSpanError::MissingElement(element_id.to_string()))
}

/// What a rewrite failure means for the element the editor was asked about.
fn on_element(err: RewriteError, element_id: &str) -> HtmlSpanError {
    match err {
        RewriteError::Scan(reason) => HtmlSpanError::Scan(reason),
        RewriteError::UnlocatableSpan { span, .. } => HtmlSpanError::UnlocatableSpan {
            element: element_id.to_string(),
            span,
        },
        RewriteError::InvalidAttributeName(name) => HtmlSpanError::InvalidAttributeName(name),
        RewriteError::NestedDestination => {
            HtmlSpanError::MoveIntoOwnSubtree(element_id.to_string())
        }
    }
}

/// Accept the rewritten markup only if it still compiles.
///
/// This is the whole of what makes an edit legal, and it is the compiler's
/// answer, not the editor's: a splice that would produce a document the project
/// cannot import returns the operation and the reason instead of letting a
/// corrupt file escape.
fn validate(path: Option<&Path>, result: String, op: &str) -> Result<String, HtmlSpanError> {
    match check(path, &result) {
        Ok(()) => Ok(result),
        Err(err) => Err(HtmlSpanError::Validation {
            op: op.to_string(),
            reason: err.to_string(),
        }),
    }
}

/// A copy's name: the original's, marked as a copy, and numbered until it is
/// one no element in the document already answers to.
fn fresh_copy_id(base: &str, taken: &mut HashSet<String>) -> String {
    let candidate = format!("{base}-copy");
    if taken.insert(candidate.clone()) {
        return candidate;
    }
    for index in 2.. {
        let candidate = format!("{base}-copy-{index}");
        if taken.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("unbounded id suffix search should always find a free id")
}

#[cfg(test)]
#[path = "../tests/ui_document/html_spans/mod.rs"]
mod tests;
