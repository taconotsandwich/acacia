//! What compilation rejects, and where.

use std::fmt;

use acacia_ui_core::compiled::CompiledUIDocumentError;
use acacia_ui_style::CssDiagnostic;

use crate::source::UISourceRange;

/// One reason a document does not compile.
#[derive(Clone, Debug, PartialEq)]
pub struct UICompileError {
    /// The originating file, when the diagnostic is attached to a source.
    pub document: Option<String>,
    /// The authored lines the problem covers: the element it is about, from
    /// its opening tag through its closing one, so a reader is pointed at the
    /// whole of what was rejected rather than at where it started.
    pub range: UISourceRange,
    /// What is wrong.
    pub kind: UICompileErrorKind,
}

impl UICompileError {
    /// A problem on `line` alone.
    pub fn at(line: u32, kind: UICompileErrorKind) -> Self {
        Self::over(UISourceRange::line(line), kind)
    }

    /// A problem covering `range`.
    pub fn over(range: UISourceRange, kind: UICompileErrorKind) -> Self {
        Self {
            document: None,
            range,
            kind,
        }
    }

    pub fn in_document(mut self, document: impl Into<String>) -> Self {
        self.document = Some(document.into());
        self
    }

    /// The first authored line the problem is on, or zero when it belongs to
    /// the document as a whole.
    pub fn line(&self) -> u32 {
        self.range.start
    }
}

impl fmt::Display for UICompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(document) = &self.document {
            write!(f, "{document}: ")?;
        }
        if self.range.is_document() {
            return write!(f, "{}", self.kind);
        }
        write!(f, "{}: {}", self.range, self.kind)
    }
}

/// Every way an authored document can be wrong.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum UICompileErrorKind {
    #[error("the page has no <!DOCTYPE html>: start it with one, or a browser lays it out in quirks mode")]
    MissingDoctype,
    #[error("cannot compose UI source: {reason}")]
    InvalidSourceImport { reason: String },
    #[error("virtual collection requires nonnegative integer acacia-overscan")]
    InvalidListLayout,
    #[error("invalid table: {reason}")]
    InvalidTable { reason: String },
    #[error("no selected package declares the element <{tag}>")]
    UnknownElement { tag: String },
    #[error("no selected package declares the attribute {name}")]
    UnknownAttribute { name: String },
    #[error("{attribute} names '{value}', which is no event the UI publishes")]
    UnknownEvent { attribute: String, value: String },
    #[error("{attribute} names no event")]
    EmptyEventList { attribute: String },
    #[error("invalid select options: {reason}")]
    InvalidSelectOptions { reason: String },
    #[error("invalid <{tag}>: {reason}")]
    InvalidPanel { tag: String, reason: String },
    #[error("acacia-id is empty")]
    EmptyLocalId,
    #[error(
        "acacia-id '{value}' is not an identity: \
         start with a letter, then letters, digits, '-' or '_'"
    )]
    InvalidLocalId { value: String },
    #[error("acacia-id '{value}' is declared twice")]
    DuplicateLocalId { value: String },
    #[error("{attribute} names no binding")]
    EmptyBindingName { attribute: String },
    #[error("{attribute} binding name '{value}' is not valid")]
    InvalidBindingName { attribute: String, value: String },
    #[error("{attribute} needs a writable text slot: <{tag}> holds mixed content")]
    TextSlotRequired { attribute: String, tag: String },
    #[error("{attribute} is declared twice on one element")]
    DuplicateBinding { attribute: String },
    #[error("<{tag}> has nothing for {attribute} to drive")]
    UnbindableTarget { attribute: String, tag: String },
    #[error("{attribute} needs an element with aria-multiselectable=\"{mode}\"")]
    SelectionModeRequired { attribute: String, mode: &'static str },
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
        "{attribute} '{value}' is not a custom element name: start with a lowercase letter, \
         include '-', keep letters, digits, '-' or '_', and do not start with 'acacia-'"
    )]
    InvalidComponentName { attribute: String, value: String },
    #[error("the component '{name}' is declared twice")]
    DuplicateComponent { name: String },
    #[error("the component '{name}' uses itself")]
    RecursiveComponent { name: String },
    #[error("<acacia-param> is only read inside an <acacia-component>")]
    ParamOutsideComponent,
    #[error("<acacia-param> holds content: close it with </acacia-param>, it is not a void element")]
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
    DuplicateSlot { component: String, name: Option<String> },
    #[error("<slot> is only read inside an <acacia-component>")]
    SlotOutsideComponent,
    #[error("slot attribute is only read directly inside a component instance")]
    FillOutsideInstance,
    #[error("{} is filled twice", slot(.name))]
    DuplicateFill { name: Option<String> },
    #[error("the component '{component}' declares no {}", slot(.name))]
    UnknownSlot { component: String, name: Option<String> },
    #[error("the item template '{name}' is declared twice")]
    DuplicateItemTemplate { name: String },
    #[error("the item template '{name}' holds no element: a record is projected as one")]
    EmptyItemTemplate { name: String },
    #[error("the item template '{name}' holds {count} elements: a record is projected as one")]
    ItemTemplateHoldsMany { name: String, count: usize },
    #[error("no item template named '{name}' is declared")]
    UnknownItemTemplate { name: String },
    #[error("acacia-items needs an acacia-item-template naming what one record looks like")]
    MissingItemTemplate,
    #[error("acacia-item-template needs an acacia-items naming the collection it repeats")]
    MissingItems,
    #[error(
        "acacia-items '{value}' is not an identity: \
             start with a letter, then letters, digits, '-' or '_'"
    )]
    InvalidCollectionName { value: String },
    #[error("the collection names '{name}' and '{other}' cannot be told apart")]
    CollectionNameCollision { name: String, other: String },
    #[error("a collection is not projected inside an item template")]
    CollectionInsideTemplate,
    #[error("the item template '{name}' needs acacia-item-key=\"$key\" on its root")]
    MissingItemKey { name: String },
    #[error("acacia-item-key is written '$key', not '{value}'")]
    InvalidItemKey { value: String },
    #[error("acacia-item-key is only read on the root of a <template>")]
    ItemKeyOutsideTemplate,
    #[error("{attribute} reads '{value}', which only an item template holds")]
    ItemReferenceOutsideTemplate { attribute: String, value: String },
    #[error(
        "{attribute} names the binding '{value}': inside an item template, write \
             $item.<field>, $key or $index"
    )]
    BindingNameInsideTemplate { attribute: String, value: String },
    #[error("{attribute} reads '{value}': write $item.<field>, $key or $index")]
    UnknownItemReference { attribute: String, value: String },
    #[error("{attribute} reads no field: write $item.<field>")]
    EmptyItemField { attribute: String },
    #[error(
        "{attribute} reads the field '{value}', which is not a name: \
             start with a letter, then letters, digits, '-' or '_'"
    )]
    InvalidItemField { attribute: String, value: String },
    #[error("the field '{name}' carries {carries}: it cannot also be read as {bound}")]
    ConflictingItemFieldKind {
        name: String,
        carries: &'static str,
        bound: &'static str,
    },
    #[error("the field names '{name}' and '{other}' cannot be told apart")]
    ItemFieldNameCollision { name: String, other: String },
    #[error("{attribute} carries {carries}, which '{value}' does not hold")]
    UnreadableItemSource {
        attribute: String,
        value: String,
        carries: &'static str,
    },
    #[error("acacia-bind-style '{value}' is not valid: {reason}")]
    InvalidStyleBinding { value: String, reason: String },
    #[error("dropped CSS: {diagnostic}")]
    DroppedCss { diagnostic: CssDiagnostic },
    #[error("{0}")]
    InvalidDocument(CompiledUIDocumentError),
}

impl UICompileErrorKind {
    /// The value compilation refused, when one was written.
    ///
    /// The message already says it, but a reader that means to put the value
    /// back in front of the author -- a field to correct, a name to rename --
    /// needs the value itself rather than the sentence it appears in.
    pub fn rejected_value(&self) -> Option<&str> {
        match self {
            Self::UnknownElement { tag } | Self::UnbindableTarget { tag, .. } => Some(tag),
            Self::UnknownAttribute { name } => Some(name),
            Self::InvalidLocalId { value }
            | Self::DuplicateLocalId { value }
            | Self::InvalidBindingName { value, .. }
            | Self::InvalidComponentName { value, .. }
            | Self::InvalidComponentParamName { value }
            | Self::UnknownComponentParamType { value, .. }
            | Self::InvalidComponentArgument { value, .. }
            | Self::UnknownEvent { value, .. } => Some(value),
            Self::DuplicateComponent { name }
            | Self::RecursiveComponent { name }
            | Self::DuplicateComponentParam { name }
            | Self::UnknownComponentParam { name }
            | Self::UnknownComponentArgument { name, .. }
            | Self::MissingComponentArgument { name, .. }
            | Self::BindingNameCollision { name, .. }
            | Self::ConflictingBindingKind { name, .. }
            | Self::DuplicateItemTemplate { name }
            | Self::EmptyItemTemplate { name }
            | Self::ItemTemplateHoldsMany { name, .. }
            | Self::UnknownItemTemplate { name }
            | Self::MissingItemKey { name }
            | Self::CollectionNameCollision { name, .. }
            | Self::ConflictingItemFieldKind { name, .. }
            | Self::ItemFieldNameCollision { name, .. } => Some(name),
            Self::InvalidCollectionName { value }
            | Self::InvalidItemKey { value }
            | Self::ItemReferenceOutsideTemplate { value, .. }
            | Self::BindingNameInsideTemplate { value, .. }
            | Self::UnknownItemReference { value, .. }
            | Self::InvalidItemField { value, .. }
            | Self::UnreadableItemSource { value, .. }
            | Self::InvalidStyleBinding { value, .. } => Some(value),
            Self::DuplicateSlot { name, .. } | Self::DuplicateFill { name } | Self::UnknownSlot { name, .. } => {
                name.as_deref()
            }
            _ => None,
        }
    }

    /// What would have been accepted in place of the rejected value.
    ///
    /// Stated as the authored words themselves -- a type name, a mode, the
    /// list of what a parameter may be -- so a reader can offer them as
    /// choices without reading the message back.
    pub fn expected(&self) -> Option<&str> {
        match self {
            Self::SelectionModeRequired { mode, .. } => Some(mode),
            Self::UnknownComponentParamType { available, .. } => Some(available),
            Self::InvalidComponentArgument { expected, .. } => Some(expected),
            Self::ConflictingBindingKind { carries, .. }
            | Self::ConflictingItemFieldKind { carries, .. }
            | Self::UnreadableItemSource { carries, .. } => Some(carries),
            _ => None,
        }
    }

    /// The authored attribute the problem is about, when one names it.
    pub fn attribute(&self) -> Option<&str> {
        match self {
            Self::EmptyBindingName { attribute }
            | Self::InvalidBindingName { attribute, .. }
            | Self::TextSlotRequired { attribute, .. }
            | Self::DuplicateBinding { attribute }
            | Self::UnbindableTarget { attribute, .. }
            | Self::SelectionModeRequired { attribute, .. }
            | Self::MissingComponentName { attribute, .. }
            | Self::InvalidComponentName { attribute, .. }
            | Self::ItemReferenceOutsideTemplate { attribute, .. }
            | Self::BindingNameInsideTemplate { attribute, .. }
            | Self::UnknownItemReference { attribute, .. }
            | Self::EmptyItemField { attribute }
            | Self::InvalidItemField { attribute, .. }
            | Self::UnreadableItemSource { attribute, .. }
            | Self::UnknownEvent { attribute, .. }
            | Self::EmptyEventList { attribute } => Some(attribute),
            Self::UnknownAttribute { name } => Some(name),
            Self::EmptyLocalId | Self::InvalidLocalId { .. } | Self::DuplicateLocalId { .. } => {
                Some(crate::source::LOCAL_ID_ATTRIBUTE)
            }
            Self::InvalidStyleBinding { .. } => Some(acacia_ui_core::authoring::BIND_STYLE_ATTRIBUTE),
            _ => None,
        }
    }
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
pub struct UICompileErrors {
    document: String,
    errors: Vec<UICompileError>,
}

impl UICompileErrors {
    /// The errors found in `document`.
    pub fn new(document: impl Into<String>, errors: Vec<UICompileError>) -> Self {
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
    pub fn errors(&self) -> &[UICompileError] {
        &self.errors
    }
}

impl fmt::Display for UICompileErrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} error(s)", self.document, self.errors.len())?;
        for error in &self.errors {
            write!(f, "\n  {error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for UICompileErrors {}
