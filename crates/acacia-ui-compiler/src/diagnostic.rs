//! What compilation rejects, and where.

use std::fmt;

use acacia_ui_core::compiled::CompiledUiDocumentError;
use acacia_ui_style::CssDiagnostic;

/// One reason a document does not compile.
#[derive(Clone, Debug, PartialEq)]
pub struct UiCompileError {
    /// The authored line the problem is on, counting from one, or zero when it
    /// belongs to the document as a whole.
    pub line: u32,
    /// What is wrong.
    pub kind: UiCompileErrorKind,
}

impl UiCompileError {
    /// A problem on `line`.
    pub fn at(line: u32, kind: UiCompileErrorKind) -> Self {
        Self { line, kind }
    }
}

impl fmt::Display for UiCompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 {
            return write!(f, "{}", self.kind);
        }
        write!(f, "line {}: {}", self.line, self.kind)
    }
}

/// Every way an authored document can be wrong.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum UiCompileErrorKind {
    #[error("no selected package declares the element <{tag}>")]
    UnknownElement { tag: String },
    #[error("data-acacia-id is empty")]
    EmptyLocalId,
    #[error(
        "data-acacia-id '{value}' is not an identity: \
         start with a letter, then letters, digits, '-' or '_'"
    )]
    InvalidLocalId { value: String },
    #[error("data-acacia-id '{value}' is declared twice")]
    DuplicateLocalId { value: String },
    #[error("{attribute} names no binding")]
    EmptyBindingName { attribute: String },
    #[error("{attribute} binding name '{value}' contains whitespace")]
    InvalidBindingName { attribute: String, value: String },
    #[error("{attribute} needs a writable text slot: <{tag}> holds mixed content")]
    TextSlotRequired { attribute: String, tag: String },
    #[error("{attribute} is declared twice on one element")]
    DuplicateBinding { attribute: String },
    #[error("dropped CSS: {diagnostic}")]
    DroppedCss { diagnostic: CssDiagnostic },
    #[error("{0}")]
    InvalidDocument(CompiledUiDocumentError),
}

/// Everything wrong with one document.
///
/// Compilation reports every problem it finds rather than the first, so an
/// author fixes a document in one pass.
#[derive(Clone, Debug, PartialEq)]
pub struct UiCompileErrors {
    document: String,
    errors: Vec<UiCompileError>,
}

impl UiCompileErrors {
    /// The errors found in `document`.
    pub fn new(document: impl Into<String>, errors: Vec<UiCompileError>) -> Self {
        Self {
            document: document.into(),
            errors,
        }
    }

    /// The document these errors belong to.
    pub fn document(&self) -> &str {
        &self.document
    }

    /// Every error, in the order they were found.
    pub fn errors(&self) -> &[UiCompileError] {
        &self.errors
    }
}

impl fmt::Display for UiCompileErrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} error(s)", self.document, self.errors.len())?;
        for error in &self.errors {
            write!(f, "\n  {error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for UiCompileErrors {}
