//! Panels: one view of one document data type, registered from the module
//! that owns it. A module adds a panel by adding its file and its document,
//! and no shared list changes.

use acacia_editor_rs::ui::{UiActionPayloadData, UiPropertyId, UiValueData};
use acacia_editor_rs::{UiAction, UiPresentation};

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
    fn action(&mut self, host: &mut PanelHost<'_>, action: UiAction<'_>) -> Result<(), String>;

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

#[acacia_script_rs::editor::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::editor::linkme)]
pub static AUDIO_PANELS: [PanelRegistration] = [..];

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
macro_rules! audio_panel {
    ($($field:ident: $value:expr),+ $(,)?) => {
        const _: () = {
            #[::acacia_script_rs::editor::linkme::distributed_slice($crate::document::AUDIO_PANELS)]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
            static PANEL: $crate::document::PanelRegistration =
                $crate::document::PanelRegistration { $($field: $value),+ };
        };
    };
}
pub(crate) use audio_panel;

/// The panels of `data_type`, the one a document opens with first.
pub fn panels_for(data_type: &str) -> Vec<&'static PanelRegistration> {
    let mut panels: Vec<_> = AUDIO_PANELS
        .iter()
        .filter(|panel| panel.data_type == data_type)
        .collect();
    panels.sort_by_key(|panel| (panel.order, panel.id));
    panels
}

/// The text an action carries, when it is a field's text changing.
pub fn action_text(action: &UiAction<'_>) -> Result<Option<String>, String> {
    if action.event.changed() != Some(UiPropertyId::TEXT) {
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
