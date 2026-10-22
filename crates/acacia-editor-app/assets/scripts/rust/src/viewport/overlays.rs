//! The declared overlays of the world viewport, each a panel in its corner.

use acacia_editor::panels::VIEWPORT;
use acacia_editor_host::editor_services::PresentedOverlay;
use acacia_ui::script::{UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::UiDocumentInstanceId;

/// One panel per overlay the world viewport holds, shown while the overlay
/// is displayed and its `Visible` holds. A hidden panel keeps its item, so
/// the canvas mounted in it keeps its retained document.
pub(crate) fn publish(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    overlays: &[PresentedOverlay],
    rows: &mut UiCollectionRows,
) {
    rows.publish(
        commands,
        document,
        "viewport-overlays",
        overlays
            .iter()
            .filter(|overlay| overlay.viewport == VIEWPORT)
            .map(|overlay| {
                UiCollectionRow::new(overlay.id.as_str())
                    .text("title", &overlay.title)
                    .flag("shown", overlay.shown())
                    .flag("has-content", overlay.document.is_some())
            })
            .collect(),
    );
}
