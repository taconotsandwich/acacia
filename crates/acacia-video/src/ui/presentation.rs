use acacia_ui_mount::{UiExtensionElement, UiExtensionElements};
use acacia_ui_paint::{UiDynamicSourceFormat, UiImagePlacement};

use super::VideoUiScratch;
use crate::instance::{VideoState, VideoSurfaceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Showing {
    Picture,
    Nothing,
    Failed,
}

pub(super) fn show(
    elements: &mut UiExtensionElements<'_>,
    element: UiExtensionElement,
    id: &VideoSurfaceId,
    showing: Showing,
    visible: bool,
    state: &VideoState,
    scratch: &mut VideoUiScratch,
) {
    let outcome = if showing == Showing::Picture && visible {
        let attached = elements
            .dynamic_image(element)
            .and_then(|existing| match existing {
                Some(source) => Ok(source),
                None => elements.attach_dynamic_image(element, UiDynamicSourceFormat::Yuv420Planar),
            });
        attached.and_then(|source| {
            // Media combines fit, crop and display geometry in the sample
            // transform. Paint keeps this quad's authored UVs.
            elements.set_image_placement(element, Some(UiImagePlacement::Authored))?;
            scratch.showing_picture.insert(id.clone(), source);
            Ok(())
        })
    } else {
        let poster = match showing {
            Showing::Nothing => state.poster(id),
            Showing::Failed => state.error_poster(id),
            Showing::Picture => None,
        };
        elements
            .set_catalog_image(element, poster)
            .and_then(|_| elements.set_image_placement(element, None).map(|_| ()))
    };
    if let Err(error) = outcome {
        tracing::warn!(%error, "video UI presentation refused");
    }
}
