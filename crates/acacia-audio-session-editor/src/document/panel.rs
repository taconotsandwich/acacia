//! Panels: one view of one document data type, registered from the module
//! that owns it. A module adds a panel by adding its file and its document,
//! and no shared list changes.

use std::collections::BTreeMap;
use std::fmt;

use acacia_editor_rs::ui::presentation::UiActionEvent;
use acacia_editor_rs::ui::{AbiDecodeError, UiActionPayloadData, UiEventId, UiEventPhase, UiPropertyId, UiValueData};
use acacia_editor_rs::{CurveEditorError, CurvePresentError, EditorContextError, UiPresentation, UiPresentationError};

use super::DocumentError;
use super::check::Diagnostic;
use super::session::DocumentSession;
use crate::catalog::CatalogError;
use crate::live::LiveError;
use acacia_audio::AudioError;

/// Failure when presenting an audio panel, handling a UI action, or parsing form input.
#[derive(Debug)]
pub enum PanelError {
    Document(DocumentError),
    Catalog(CatalogError),
    Live(LiveError),
    Audio(AudioError),
    EditorContext(EditorContextError),
    UiPresentation(UiPresentationError),
    ActionDecode(AbiDecodeError),
    CurveEditor(CurveEditorError),
    CurvePresent(CurvePresentError),
    MissingElement { id: String },
    InvalidFieldValue { value: String, expected: String },
    InvalidInput(String),
}

impl From<DocumentError> for PanelError {
    fn from(error: DocumentError) -> Self {
        Self::Document(error)
    }
}

impl From<CatalogError> for PanelError {
    fn from(error: CatalogError) -> Self {
        Self::Catalog(error)
    }
}

impl From<LiveError> for PanelError {
    fn from(error: LiveError) -> Self {
        Self::Live(error)
    }
}

impl From<AudioError> for PanelError {
    fn from(error: AudioError) -> Self {
        Self::Audio(error)
    }
}

impl From<EditorContextError> for PanelError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl From<UiPresentationError> for PanelError {
    fn from(error: UiPresentationError) -> Self {
        Self::UiPresentation(error)
    }
}

impl From<AbiDecodeError> for PanelError {
    fn from(error: AbiDecodeError) -> Self {
        Self::ActionDecode(error)
    }
}

impl From<CurveEditorError> for PanelError {
    fn from(error: CurveEditorError) -> Self {
        Self::CurveEditor(error)
    }
}

impl From<CurvePresentError> for PanelError {
    fn from(error: CurvePresentError) -> Self {
        Self::CurvePresent(error)
    }
}

impl fmt::Display for PanelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Document(error) => write!(f, "{error}"),
            Self::Catalog(error) => write!(f, "{error}"),
            Self::Live(error) => write!(f, "{error}"),
            Self::Audio(error) => write!(f, "{error}"),
            Self::EditorContext(error) => write!(f, "{error}"),
            Self::UiPresentation(error) => write!(f, "{error}"),
            Self::ActionDecode(error) => write!(f, "{error}"),
            Self::CurveEditor(error) => write!(f, "{error}"),
            Self::CurvePresent(error) => write!(f, "{error}"),
            Self::MissingElement { id } => write!(f, "The panel document has no element '{id}'"),
            Self::InvalidInput(message) => write!(f, "{message}"),
            Self::InvalidFieldValue { value, expected } => write!(f, "'{value}' is not {expected}."),
        }
    }
}

impl std::error::Error for PanelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Document(error) => Some(error),
            Self::Catalog(error) => Some(error),
            Self::Live(error) => Some(error),
            Self::Audio(error) => Some(error),
            Self::EditorContext(error) => Some(error),
            Self::UiPresentation(error) => Some(error),
            Self::ActionDecode(error) => Some(error),
            Self::CurveEditor(error) => Some(error),
            Self::CurvePresent(error) => Some(error),
            _ => None,
        }
    }
}

/// What a panel works on while it presents or handles an action.
pub struct PanelHost<'a> {
    pub document: &'a mut DocumentSession,
    pub presentation: &'a UiPresentation,
}

impl PanelHost<'_> {
    /// Show `text` on the element `id` of the panel's document.
    pub fn set_text(&self, id: &str, text: &str) -> Result<(), PanelError> {
        let element = self
            .presentation
            .find_element(id)?
            .ok_or_else(|| PanelError::MissingElement { id: id.into() })?;
        self.presentation.set_text(element, text)?;
        Ok(())
    }
}

/// One view of a document. A deck makes one when it mounts the panel and drops
/// it when the document closes or another panel takes over.
pub trait AudioPanel {
    /// Show the document: on mount, and again whenever its text changes from
    /// anywhere but this panel's own actions.
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError>;

    /// Handle an action of an element the registration lists. The deck shows
    /// an error returned here as a diagnostic, and the window stays usable.
    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError>;

    /// What work of the panel's that runs apart from the window has to say:
    /// the element to show it on, and the text. The deck asks on every update
    /// and sets only that element, so a field being typed into keeps its text.
    fn poll(&mut self) -> Option<(&'static str, String)> {
        None
    }
}

/// One panel, as [`audio_panel!`] registers it.
pub struct PanelRegistration {
    /// Unique among panels, such as `acacia-audio.event.general`.
    pub id: &'static str,
    pub title: &'static str,
    /// The `type` header of the documents it shows.
    pub data_type: &'static str,
    /// Its UI document, `package://acacia-audio/<module>/<doc>.html`, which
    /// must also carry every element of [`super::CHROME_ACTIONS`].
    pub document: &'static str,
    /// An element only this document has, to know it has mounted.
    pub landmark: &'static str,
    /// Lowest first: the lowest panel of a data type shows when one opens.
    pub order: i32,
    /// The elements whose actions reach [`AudioPanel::action`].
    pub actions: &'static [&'static str],
    pub make: fn() -> Box<dyn AudioPanel>,
}

/// Register a panel. `make` builds one, as a `fn() -> Box<dyn AudioPanel>`:
///
/// ```ignore
/// audio_panel! {
///     id: "acacia-audio.event.general",
///     title: "General",
///     data_type: "acacia.audio.audioevent",
///     document: "package://acacia-audio/event/event.html",
///     landmark: "event-name",
///     order: 0,
///     actions: &["event-name"],
///     make: || Box::new(EventPanel),
/// }
/// ```
#[macro_export]
macro_rules! audio_panel {
    ($($field:ident: $value:expr),+ $(,)?) => {
        const AUDIO_PANEL: $crate::document::PanelRegistration =
            $crate::document::PanelRegistration { $($field: $value),+ };

        pub(crate) fn register_audio_panel(
            registry: &mut acacia_editor_protocol::EditorRegistry,
        ) {
            registry.add(AUDIO_PANEL);
        }
    };
}

/// The panels of `data_type`, the one a document opens with first.
pub fn panels_for(data_type: &str) -> Vec<&'static PanelRegistration> {
    let mut panels: Vec<_> = acacia_editor_protocol::editor_registry()
        .entries::<PanelRegistration>()
        .iter()
        .filter(|panel| panel.data_type == data_type)
        .collect();
    panels.sort_by_key(|panel| (panel.order, panel.id));
    panels
}

/// The text an action carries, when it is a field's live text edit.
pub fn action_text(action: &UiActionEvent<'_>) -> Result<Option<String>, PanelError> {
    if action.event.what() != (UiEventId::Input, UiEventPhase::End)
        || action.event.subject != UiPropertyId::TEXT.value()
    {
        return Ok(None);
    }
    let Ok(UiActionPayloadData::Value(value)) = action.event.payload.data() else {
        return Ok(None);
    };
    let Ok(UiValueData::Text(text)) = value.data() else {
        return Ok(None);
    };
    action
        .message
        .string(text)
        .map(|text| Some(text.to_string()))
        .map_err(PanelError::ActionDecode)
}

#[cfg(test)]
#[path = "../tests/document/panel.rs"]
mod tests;

/// Map of typed text field values keyed by authored UI element id.
#[derive(Default)]
pub struct FormInputs(BTreeMap<String, String>);

impl FormInputs {
    pub fn insert(&mut self, id: String, value: String) {
        self.0.insert(id, value);
    }

    pub fn typed(&self, id: &str) -> &str {
        self.0.get(id).map_or("", |value| value.trim())
    }

    pub fn overlay<T: std::str::FromStr>(
        &self,
        id: &str,
        value: &mut T,
        error: impl FnOnce(&str) -> String,
    ) -> Result<(), PanelError> {
        let text = self.typed(id);
        if !text.is_empty() {
            *value = text.parse().map_err(|_| PanelError::InvalidInput(error(text)))?;
        }
        Ok(())
    }

    pub fn overlay_parse<T: std::str::FromStr>(&self, id: &str, value: &mut T) -> Result<(), PanelError> {
        let text = self.typed(id);
        if !text.is_empty() {
            *value = text.parse().map_err(|_| PanelError::InvalidFieldValue {
                value: text.into(),
                expected: "a valid value".into(),
            })?;
        }
        Ok(())
    }

    pub fn overlay_f32(&self, id: &str, value: &mut f32) -> Result<(), PanelError> {
        let text = self.typed(id);
        if !text.is_empty() {
            *value = text
                .parse()
                .ok()
                .filter(|number: &f32| number.is_finite())
                .ok_or_else(|| PanelError::InvalidFieldValue {
                    value: text.into(),
                    expected: "a number".into(),
                })?;
        }
        Ok(())
    }

    pub fn parse_f32(&self, id: &str, blank: Option<f32>) -> Result<f32, PanelError> {
        let text = self.typed(id);
        if let (true, Some(value)) = (text.is_empty(), blank) {
            return Ok(value);
        }
        text.parse()
            .ok()
            .filter(|number: &f32| number.is_finite())
            .ok_or_else(|| PanelError::InvalidFieldValue {
                value: text.into(),
                expected: "a number".into(),
            })
    }

    pub fn parse_f64_as(&self, id: &str, kind: &str) -> Result<f64, PanelError> {
        let value = self.typed(id);
        value
            .parse()
            .ok()
            .filter(|number: &f64| number.is_finite())
            .ok_or_else(|| PanelError::InvalidFieldValue {
                value: value.into(),
                expected: kind.into(),
            })
    }

    pub fn parse_usize(&self, id: &str, what: &str) -> Result<usize, PanelError> {
        let value = self.typed(id);
        value.parse().map_err(|_| PanelError::InvalidFieldValue {
            value: value.into(),
            expected: format!("a {what}"),
        })
    }

    pub fn parse_or<T: std::str::FromStr>(&self, id: &str, blank: T, what: &str) -> Result<T, PanelError> {
        let text = self.typed(id);
        if text.is_empty() {
            Ok(blank)
        } else {
            text.parse().map_err(|_| PanelError::InvalidFieldValue {
                value: text.into(),
                expected: what.into(),
            })
        }
    }
}

/// An [`AudioPanel`] backed by form fields and click commands whose failures
/// are reported into document diagnostics before re-presenting.
pub trait FormAudioPanel: AudioPanel {
    fn form_input(&mut self, host: &mut PanelHost<'_>, id: &str, value: String) -> Result<bool, PanelError>;
    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError>;
}

/// Shared [`AudioPanel::action`] implementation for [`FormAudioPanel`] types.
pub fn form_action<P: FormAudioPanel>(
    panel: &mut P,
    host: &mut PanelHost<'_>,
    action: UiActionEvent<'_>,
) -> Result<(), PanelError> {
    let id = action.authored_id()?.to_string();
    if let Some(value) = action_text(&action)? {
        return if panel.form_input(host, &id, value)? {
            panel.present(host)
        } else {
            Ok(())
        };
    }
    if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
        return Ok(());
    }
    host.document.clear_diagnostics();
    if let Err(error) = panel.form_command(host, &id) {
        host.document.report(Diagnostic::error(None, error.to_string()));
    }
    panel.present(host)
}
