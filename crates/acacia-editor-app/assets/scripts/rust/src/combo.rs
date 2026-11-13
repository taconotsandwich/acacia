use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiElementId, UiLengthPercentage, UiPropertyValue, UiPropertyValueData};

/// A combo field's option list, which opens under the field as Slint's
/// combo list does.
#[derive(Clone, Default)]
pub struct ComboList {
    /// The field's width while its list is asked open.
    open: Option<f32>,
    /// The list's popup while it is shown.
    shown: Option<UiElementId>,
}

impl ComboList {
    /// Ask the list open under the field `event` pressed.
    pub fn ask(&mut self, event: &UiActionEvent, snapshot: Option<&UiPresentationSnapshot>) {
        let width = snapshot
            .and_then(|snapshot| snapshot.element(event.source()))
            .and_then(|record| record.rect.get())
            .map_or(0.0, |rect| rect.width.get());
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
        commands: &mut UiPresentationCommands,
        field: Option<UiElementId>,
        popup: Option<UiElementId>,
        count: usize,
    ) {
        let (Some(field), Some(popup)) = (field, popup) else {
            return;
        };
        let Some(width) = self.open else {
            if self.shown.take().is_some() {
                commands.close_popup(popup);
                commands.set_class(field, "picker-open", false);
            }
            return;
        };
        if self.shown.is_some() {
            return;
        }
        let height = (count as f32 * 24.0 + 2.0).min(260.0);
        for (name, value) in [("width", width.max(120.0)), ("height", height)] {
            commands.set_style(
                popup,
                acacia_ui::longhand_id(name).unwrap(),
                UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
                    UiLengthPercentage::px(value),
                )),
            );
        }
        commands.set_class(field, "picker-open", true);
        commands.open_popup(popup, Some(field));
        self.shown = Some(popup);
    }
}
