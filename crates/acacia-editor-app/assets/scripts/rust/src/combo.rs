use acacia_core::Entity;
use acacia_ui_api::UIEvent;
use acacia_ui_mount::dom::Document;
use acacia_ui_mount::engine::show_popover_at;

/// A combo field's option list, which opens under the field as Slint's
/// combo list does.
#[derive(Clone, Default)]
pub struct ComboList {
    /// The field's width while its list is asked open.
    open: Option<f32>,
    /// The list's popup while it is shown.
    shown: Option<Entity>,
}

impl ComboList {
    /// Ask the list open under the field `event` pressed.
    pub fn ask(&mut self, event: &UIEvent, doc: Option<&Document<'_>>) {
        let width = doc
            .and_then(|doc| crate::presentation::element_rect(doc, event.target()))
            .map_or(0.0, |rect| rect.width);
        self.open = Some(width);
    }

    /// Ask the list closed, as a choice or a click away does.
    pub fn close(&mut self) {
        self.open = None;
    }

    /// Opens the list under `field`, at least 120 pixels wide and a 24 pixel
    /// row per option up to 260, or closes it.
    pub fn show(
        &mut self,
        doc: &Document<'_>,
        prefix: &str,
        field: Option<Entity>,
        popup: Option<Entity>,
        count: usize,
    ) {
        let (Some(field_entity), Some(popup_entity)) = (field, popup) else {
            return;
        };
        let (Some(field), Some(popup)) = (doc.get_element(field_entity), doc.get_element(popup_entity)) else {
            return;
        };
        let Some(width) = self.open else {
            if self.shown.take().is_some() {
                let _ = popup.close();
                let _ = field.class_list().remove("picker-open");
            }
            return;
        };
        if self.shown.is_some() {
            return;
        }
        let height = (count as f32 * 24.0 + 2.0).min(260.0);
        crate::presentation::size(doc, prefix, [width.max(120.0), height]);
        let _ = field.class_list().add("picker-open");
        let _ = show_popover_at(&popup, Some(field_entity));
        self.shown = Some(popup_entity);
    }
}
