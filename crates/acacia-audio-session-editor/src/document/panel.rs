//! Panels: one view of one document data type, registered from the module
//! that owns it. A module adds a panel by adding its file and its document,
//! and no shared list changes.

use acacia_editor_rs::UiPresentation;
use acacia_editor_rs::ui::presentation::UiActionEvent;
use std::collections::BTreeMap;

use acacia_editor_rs::ui::{UiActionPayloadData, UiEventId, UiEventPhase, UiPropertyId, UiValueData};

use super::check::Diagnostic;

use super::session::DocumentSession;

/// What a panel works on while it presents or handles an action.
pub struct PanelHost<'a> {
    pub document: &'a mut DocumentSession,
    pub presentation: &'a UiPresentation,
}

impl PanelHost<'_> {
    /// Show `text` on the element `id` of the panel's document.
    pub fn set_text(&self, id: &str, text: &str) -> Result<(), String> {
        let element = self
            .presentation
            .find_element(id)?
            .ok_or_else(|| format!("The panel document has no element '{id}'"))?;
        self.presentation.set_text(element, text)?;
        Ok(())
    }
}

/// One view of a document. A deck makes one when it mounts the panel and drops
/// it when the document closes or another panel takes over.
pub trait AudioPanel {
    /// Show the document: on mount, and again whenever its text changes from
    /// anywhere but this panel's own actions.
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), String>;

    /// Handle an action of an element the registration lists. The deck shows
    /// an error returned here as a diagnostic, and the window stays usable.
    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), String>;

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
pub fn action_text(action: &UiActionEvent<'_>) -> Result<Option<String>, String> {
    if action.event.what() != (UiEventId::Input, UiEventPhase::End) || action.event.subject != UiPropertyId::TEXT.get()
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
        .map_err(|error| error.to_string())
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
    ) -> Result<(), String> {
        let text = self.typed(id);
        if !text.is_empty() {
            *value = text.parse().map_err(|_| error(text))?;
        }
        Ok(())
    }

    pub fn overlay_parse<T: std::str::FromStr>(&self, id: &str, value: &mut T) -> Result<(), String> {
        self.overlay(id, value, |text| format!("'{text}' is not a valid value."))
    }

    pub fn overlay_f32(&self, id: &str, value: &mut f32) -> Result<(), String> {
        let text = self.typed(id);
        if !text.is_empty() {
            *value = text
                .parse()
                .ok()
                .filter(|number: &f32| number.is_finite())
                .ok_or_else(|| format!("'{text}' is not a number."))?;
        }
        Ok(())
    }

    pub fn parse_f32(&self, id: &str, blank: Option<f32>) -> Result<f32, String> {
        let text = self.typed(id);
        if let (true, Some(value)) = (text.is_empty(), blank) {
            return Ok(value);
        }
        text.parse()
            .ok()
            .filter(|number: &f32| number.is_finite())
            .ok_or_else(|| format!("'{text}' is not a number."))
    }

    pub fn parse_f64_as(&self, id: &str, kind: &str) -> Result<f64, String> {
        let value = self.typed(id);
        value
            .parse()
            .ok()
            .filter(|number: &f64| number.is_finite())
            .ok_or_else(|| format!("'{value}' is not {kind}."))
    }

    pub fn parse_usize(&self, id: &str, what: &str) -> Result<usize, String> {
        let value = self.typed(id);
        value.parse().map_err(|_| format!("'{value}' is not a {what}."))
    }

    pub fn parse_or<T: std::str::FromStr>(&self, id: &str, blank: T, what: &str) -> Result<T, String> {
        let text = self.typed(id);
        if text.is_empty() {
            Ok(blank)
        } else {
            text.parse().map_err(|_| format!("'{text}' is not {what}."))
        }
    }
}

/// An [`AudioPanel`] backed by form fields and click commands whose failures
/// are reported into document diagnostics before re-presenting.
pub trait FormAudioPanel: AudioPanel {
    fn form_input(&mut self, host: &mut PanelHost<'_>, id: &str, value: String) -> Result<bool, String>;
    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), String>;
}

/// Shared [`AudioPanel::action`] implementation for [`FormAudioPanel`] types.
pub fn form_action<P: FormAudioPanel>(
    panel: &mut P,
    host: &mut PanelHost<'_>,
    action: UiActionEvent<'_>,
) -> Result<(), String> {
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
    if let Err(message) = panel.form_command(host, &id) {
        host.document.report(Diagnostic::error(None, message));
    }
    panel.present(host)
}
