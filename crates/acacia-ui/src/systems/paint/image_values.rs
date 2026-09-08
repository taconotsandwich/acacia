use super::*;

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

pub(super) fn ui_background_image_layout(style: &ComputedStyle) -> UiBackgroundImageLayout {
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
pub(super) fn ui_image_sampler(value: ImageRendering) -> UiImageSampler {
    match value {
        ImageRendering::Smooth => UiImageSampler::Smooth,
        ImageRendering::Pixelated => UiImageSampler::Pixelated,
    }
}

pub(super) fn image_quad(layout: &acacia_ui_layout::LayoutResult, opacity: f32) -> UiTextInstance {
    UiTextInstance {
        position: [layout.x, layout.y],
        size: [layout.width, layout.height],
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        color: [1.0, 1.0, 1.0, opacity],
    }
}
