use acacia_ui_mount::{UiExtensionElement, UiExtensionElements};
use acacia_ui_paint::{UiDynamicSourceFormat, UiImagePlacement};

use super::VideoUiScratch;
use crate::decode::FramePayload;
use crate::instance::{VideoState, VideoSurfaceId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Showing {
    Picture(UiDynamicSourceFormat),
    Nothing,
    Failed,
}

pub(super) fn dynamic_format(payload: &FramePayload) -> UiDynamicSourceFormat {
    match payload {
        FramePayload::Yuv420Planar(_) => UiDynamicSourceFormat::Yuv420Planar,
        FramePayload::GpuNv12(_) => UiDynamicSourceFormat::Nv12,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DynamicSourceAction {
    Reuse(acacia_ui_paint::UiDynamicSourceId),
    Reattach,
    Attach,
}

pub(super) fn dynamic_source_action(
    existing: Option<acacia_ui_paint::UiDynamicSourceId>,
    attached_format: Option<UiDynamicSourceFormat>,
    format: UiDynamicSourceFormat,
) -> DynamicSourceAction {
    match existing {
        Some(source) if attached_format == Some(format) => DynamicSourceAction::Reuse(source),
        Some(_) => DynamicSourceAction::Reattach,
        None => DynamicSourceAction::Attach,
    }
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
    let outcome = if let (Showing::Picture(format), true) = (showing, visible) {
        let attached = elements.dynamic_image(element).and_then(|existing| {
            match dynamic_source_action(existing, scratch.attached_formats.get(id).copied(), format) {
                DynamicSourceAction::Reuse(source) => Ok(source),
                DynamicSourceAction::Reattach => {
                    elements.detach_dynamic_image(element)?;
                    elements.attach_dynamic_image(element, format)
                }
                DynamicSourceAction::Attach => elements.attach_dynamic_image(element, format),
            }
        });
        attached.and_then(|source| {
            // Media combines fit, crop and display geometry in the sample
            // transform. Paint keeps this quad's authored UVs.
            elements.set_image_placement(element, Some(UiImagePlacement::Authored))?;
            scratch.attached_formats.insert(id.clone(), format);
            scratch.showing_picture.insert(id.clone(), source);
            Ok(())
        })
    } else {
        let poster = match showing {
            Showing::Nothing => state.poster(id),
            Showing::Failed => state.error_poster(id),
            Showing::Picture(_) => None,
        };
        elements
            .set_catalog_image(element, poster)
            .and_then(|_| elements.set_image_placement(element, None).map(|_| ()))
    };
    if let Err(error) = outcome {
        tracing::warn!(%error, "video UI presentation refused");
    }
}
