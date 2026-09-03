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
    #[error("<{tag}> has nothing for {attribute} to drive")]
    UnbindableTarget { attribute: String, tag: String },
    #[error("{attribute} needs an element with selection-mode=\"{mode}\"")]
    SelectionModeRequired {
        attribute: String,
        mode: &'static str,
    },
    #[error("the binding '{name}' carries {carries}: it cannot also be bound to {bound}")]
    ConflictingBindingKind {
        name: String,
        carries: &'static str,
        bound: &'static str,
    },
    #[error("the binding names '{name}' and '{other}' cannot be told apart")]
    BindingNameCollision { name: String, other: String },
    #[error("<{tag}> needs a {attribute}")]
    MissingComponentName { tag: String, attribute: String },
    #[error(
        "{attribute} '{value}' is not an identity: \
         start with a letter, then letters, digits, '-' or '_'"
    )]
    InvalidComponentName { attribute: String, value: String },
    #[error("the component '{name}' is declared twice")]
    DuplicateComponent { name: String },
    #[error("no component named '{name}' is declared")]
    UnknownComponent { name: String },
    #[error("the component '{name}' uses itself")]
    RecursiveComponent { name: String },
    #[error("<ui-param> is only read inside a <ui-component>")]
    ParamOutsideComponent,
    #[error("<ui-param> holds content: close it with </ui-param>, it is not a void element")]
    ParamHoldsContent,
    #[error("the parameter '{name}' is declared twice")]
    DuplicateComponentParam { name: String },
    #[error(
        "'{value}' is not a parameter name: start with a letter, then letters, \
         digits or '_'; a parameter has no '-' because $name ends where its name does"
    )]
    InvalidComponentParamName { value: String },
    #[error("'{name}' is not a parameter of this component")]
    UnknownComponentParam { name: String },
    #[error("the parameter '{name}' has no type '{value}'; write one of: {available}")]
    UnknownComponentParamType {
        name: String,
        value: String,
        available: &'static str,
    },
    #[error("'{name}' is not a parameter of the component '{component}'")]
    UnknownComponentArgument { component: String, name: String },
    #[error("the component '{component}' has no default for '{name}'")]
    MissingComponentArgument { component: String, name: String },
    #[error("'{name}' takes a {expected}, not '{value}'")]
    InvalidComponentArgument {
        name: String,
        expected: &'static str,
        value: String,
    },
    #[error("{} is declared twice by the component '{component}'", slot(.name))]
    DuplicateSlot {
        component: String,
        name: Option<String>,
    },
    #[error("<ui-slot> is only read inside a <ui-component>")]
    SlotOutsideComponent,
    #[error("<ui-fill> is only read directly inside a <ui-use>")]
    FillOutsideInstance,
    #[error("{} is filled twice", slot(.name))]
    DuplicateFill { name: Option<String> },
    #[error("the component '{component}' declares no {}", slot(.name))]
    UnknownSlot {
        component: String,
        name: Option<String>,
    },
    #[error("dropped CSS: {diagnostic}")]
    DroppedCss { diagnostic: CssDiagnostic },
    #[error("{0}")]
    InvalidDocument(CompiledUiDocumentError),
}

/// How a slot is named in a message.
fn slot(name: &Option<String>) -> String {
    match name {
        Some(name) => format!("the slot '{name}'"),
        None => "the default slot".to_owned(),
    }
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
