use acacia_ui_mount::{UIExtensionElement, UIExtensionElements};
use acacia_ui_paint::{UIDynamicSourceFormat, UIImagePlacement};

use super::{AuthoredSurface, VideoUIScratch};
use crate::decode::FramePayload;
use crate::instance::VideoSurfaceId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Showing {
    Picture(UIDynamicSourceFormat),
    Nothing,
    Failed,
}

pub(super) fn dynamic_format(payload: &FramePayload) -> UIDynamicSourceFormat {
    match payload {
        FramePayload::Yuv420Planar(_) => UIDynamicSourceFormat::Yuv420Planar,
        FramePayload::GpuNv12(_) => UIDynamicSourceFormat::Nv12,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DynamicSourceAction {
    Reuse(acacia_ui_paint::UIDynamicSourceId),
    Reattach,
    Attach,
}

pub(super) fn dynamic_source_action(
    existing: Option<acacia_ui_paint::UIDynamicSourceId>,
    attached_format: Option<UIDynamicSourceFormat>,
    format: UIDynamicSourceFormat,
) -> DynamicSourceAction {
    match existing {
        Some(source) if attached_format == Some(format) => DynamicSourceAction::Reuse(source),
        Some(_) => DynamicSourceAction::Reattach,
        None => DynamicSourceAction::Attach,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    world: &mut acacia_ecs::World,
    elements: &mut UIExtensionElements<'_>,
    element: UIExtensionElement,
    id: &VideoSurfaceId,
    showing: Showing,
    visible: bool,
    markup: &AuthoredSurface,
    scratch: &mut VideoUIScratch,
) {
    let outcome = if let (Showing::Picture(format), true) = (showing, visible) {
        let attached = elements.dynamic_image(world, element).and_then(|existing| {
            match dynamic_source_action(existing, scratch.attached_formats.get(id).copied(), format) {
                DynamicSourceAction::Reuse(source) => Ok(source),
                DynamicSourceAction::Reattach => {
                    elements.detach_dynamic_image(world, element)?;
                    elements.attach_dynamic_image(world, element, format)
                }
                DynamicSourceAction::Attach => elements.attach_dynamic_image(world, element, format),
            }
        });
        attached.and_then(|source| {
            // Media combines fit, crop and display geometry in the sample
            // transform. Paint keeps this quad's authored UVs.
            elements.set_image_placement(world, element, Some(UIImagePlacement::Authored))?;
            scratch.attached_formats.insert(id.clone(), format);
            scratch.showing_picture.insert(id.clone(), source);
            Ok(())
        })
    } else {
        let poster = match showing {
            Showing::Nothing => markup.poster.as_deref(),
            Showing::Failed => markup.error_poster.as_deref().or(markup.poster.as_deref()),
            Showing::Picture(_) => None,
        };
        elements
            .set_catalog_image(world, element, poster)
            .and_then(|_| elements.set_image_placement(world, element, None).map(|_| ()))
    };
    if let Err(error) = outcome {
        tracing::warn!(%error, "video UI presentation refused");
    }
}
