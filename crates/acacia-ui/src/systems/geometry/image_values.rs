use acacia_ui_paint::{
    UiBackgroundImageLayout, UiBackgroundPositionAxis, UiBackgroundRepeatStyle, UiBackgroundSize,
    UiBackgroundSizeValue, UiImageLength, UiImageSampler, UiObjectFit, UiObjectImageLayout,
    UiTextInstance,
};
use acacia_ui_style::{
    BackgroundImage, BackgroundPositionAxis, BackgroundRepeatStyle, BackgroundSize,
    BackgroundSizeValue, ComputedStyle, ImageRendering, LengthPercentage, ObjectFit,
};

use super::boxes::background_paint_box;

fn ui_image_length(value: LengthPercentage) -> UiImageLength {
    match value {
        LengthPercentage::Px(value) => UiImageLength::Px(value),
        LengthPercentage::Percent(value) => UiImageLength::Percent(value),
    }
}

fn ui_background_size_value(value: BackgroundSizeValue) -> UiBackgroundSizeValue {
    match value {
        BackgroundSizeValue::Auto => UiBackgroundSizeValue::Auto,
        BackgroundSizeValue::Length(value) => UiBackgroundSizeValue::Length(ui_image_length(value)),
    }
}

fn ui_background_position_axis(value: BackgroundPositionAxis) -> UiBackgroundPositionAxis {
    match value {
        BackgroundPositionAxis::Offset(value) => {
            UiBackgroundPositionAxis::Offset(ui_image_length(value))
        }
        BackgroundPositionAxis::Start(value) => {
            UiBackgroundPositionAxis::Start(ui_image_length(value))
        }
        BackgroundPositionAxis::End(value) => UiBackgroundPositionAxis::End(ui_image_length(value)),
    }
}

fn ui_background_repeat_style(value: BackgroundRepeatStyle) -> UiBackgroundRepeatStyle {
    match value {
        BackgroundRepeatStyle::Repeat => UiBackgroundRepeatStyle::Repeat,
        BackgroundRepeatStyle::NoRepeat => UiBackgroundRepeatStyle::NoRepeat,
        BackgroundRepeatStyle::Space => UiBackgroundRepeatStyle::Space,
        BackgroundRepeatStyle::Round => UiBackgroundRepeatStyle::Round,
    }
}

pub(crate) fn ui_background_image_layout(style: &ComputedStyle) -> UiBackgroundImageLayout {
    let size = match style.background_size {
        BackgroundSize::Explicit { width, height } => UiBackgroundSize::Explicit {
            width: ui_background_size_value(width),
            height: ui_background_size_value(height),
        },
        BackgroundSize::Cover => UiBackgroundSize::Cover,
        BackgroundSize::Contain => UiBackgroundSize::Contain,
    };
    UiBackgroundImageLayout {
        size,
        position: [
            ui_background_position_axis(style.background_position.x),
            ui_background_position_axis(style.background_position.y),
        ],
        repeat: [
            ui_background_repeat_style(style.background_repeat.x),
            ui_background_repeat_style(style.background_repeat.y),
        ],
    }
}

fn ui_object_fit(value: ObjectFit) -> UiObjectFit {
    match value {
        ObjectFit::Fill => UiObjectFit::Fill,
        ObjectFit::Contain => UiObjectFit::Contain,
        ObjectFit::Cover => UiObjectFit::Cover,
        ObjectFit::None => UiObjectFit::None,
        ObjectFit::ScaleDown => UiObjectFit::ScaleDown,
    }
}

pub(crate) fn ui_object_image_layout(style: &ComputedStyle) -> UiObjectImageLayout {
    UiObjectImageLayout {
        fit: ui_object_fit(style.object_fit),
        position: [
            ui_background_position_axis(style.object_position.x),
            ui_background_position_axis(style.object_position.y),
        ],
    }
}

/// The quad an image fills: the element's box, whole and unflipped. What the
/// image does inside it is the placement's business, not the quad's.
/// The sampler policy an element's images are filtered with.
pub(crate) fn ui_image_sampler(value: ImageRendering) -> UiImageSampler {
    match value {
        ImageRendering::Smooth => UiImageSampler::Smooth,
        ImageRendering::Pixelated => UiImageSampler::Pixelated,
    }
}

pub(crate) fn image_quad(layout: &acacia_ui_layout::LayoutResult, opacity: f32) -> UiTextInstance {
    UiTextInstance {
        position: [layout.x, layout.y],
        size: [layout.width, layout.height],
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        color: [1.0, 1.0, 1.0, opacity],
    }
}

impl crate::MountedUiInstance {
    /// Capture an image position using paint's fitted image size. `background`
    /// selects the CSS background; otherwise this reads replaced content.
    /// Metrics describe the last resolved frame; absent images use paint's
    /// unknown-size fallback. Runtime placement overrides remain authoritative.
    pub fn image_position(
        &self,
        element: acacia_ui_api::UiElementId,
        background: bool,
        metrics: Option<&acacia_ui_paint::UiImageMetrics>,
    ) -> Result<[f32; 2], crate::UiHandleRefusal> {
        let index = self.resolve(element)?;
        let [width, height] = self
            .layout_size(index)
            .ok_or(crate::UiHandleRefusal::UnsupportedValue)?;
        let style = self.style(index);
        let view = self.view();
        if background {
            let natural = match &style.background_image {
                BackgroundImage::Url(key) => metrics.and_then(|m| m.asset_size(key)),
                _ => None,
            }
            .unwrap_or([0.; 2]);
            let bounds = acacia_ui_layout::LayoutResult {
                x: 0.,
                y: 0.,
                width,
                height,
            };
            let area = background_paint_box(style, &bounds, [0.; 4]).rect;
            Ok(ui_background_image_layout(style)
                .position_offset(natural, [area.width, area.height]))
        } else {
            let natural = if let Some(source) = view.image_source(index) {
                metrics.and_then(|m| m.source_size(source))
            } else if view.node(index).tag == "img" {
                view.value(index, "src")
                    .and_then(|key| metrics.and_then(|m| m.asset_size(key)))
            } else {
                None
            }
            .unwrap_or([0.; 2]);
            Ok(ui_object_image_layout(style).position_offset(natural, [width, height]))
        }
    }
}
