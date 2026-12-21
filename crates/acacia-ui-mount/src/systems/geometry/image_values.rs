use acacia_ui_api::UIImageSampler;
use acacia_ui_paint::{
    UIBackgroundImageLayout, UIBackgroundPositionAxis, UIBackgroundSize, UIBackgroundSizeValue, UIImageLength,
    UIObjectImageLayout, UITextInstance,
};
use acacia_ui_style::{
    BackgroundImage, BackgroundPositionAxis, BackgroundSize, BackgroundSizeValue, ComputedStyle, LengthPercentage,
};

use super::boxes::{containing_block_width, content_paint_box, paint_box};

fn ui_image_length(value: LengthPercentage) -> UIImageLength {
    match value {
        LengthPercentage::Px(value) => UIImageLength::Px(value),
        LengthPercentage::Percent(value) => UIImageLength::Percent(value),
        LengthPercentage::Calc(id) => UIImageLength::Px(id.evaluate(0.0)),
    }
}

fn ui_background_size_value(value: BackgroundSizeValue) -> UIBackgroundSizeValue {
    match value {
        BackgroundSizeValue::Auto => UIBackgroundSizeValue::Auto,
        BackgroundSizeValue::Length(value) => UIBackgroundSizeValue::Length(ui_image_length(value)),
    }
}

fn ui_background_position_axis(value: BackgroundPositionAxis) -> UIBackgroundPositionAxis {
    match value {
        BackgroundPositionAxis::Offset(value) => UIBackgroundPositionAxis::Offset(ui_image_length(value)),
        BackgroundPositionAxis::Start(value) => UIBackgroundPositionAxis::Start(ui_image_length(value)),
        BackgroundPositionAxis::End(value) => UIBackgroundPositionAxis::End(ui_image_length(value)),
    }
}

fn image_layout(
    size: BackgroundSize,
    position: acacia_ui_style::BackgroundPosition,
    repeat: acacia_ui_style::BackgroundRepeat,
) -> UIBackgroundImageLayout {
    let size = match size {
        BackgroundSize::Explicit { width, height } => UIBackgroundSize::Explicit {
            width: ui_background_size_value(width),
            height: ui_background_size_value(height),
        },
        BackgroundSize::Cover => UIBackgroundSize::Cover,
        BackgroundSize::Contain => UIBackgroundSize::Contain,
    };
    UIBackgroundImageLayout {
        size,
        position: [
            ui_background_position_axis(position.x),
            ui_background_position_axis(position.y),
        ],
        repeat: [repeat.x, repeat.y],
    }
}

fn layer_value<T: Copy>(values: &[T], layer: usize, default: T) -> T {
    if values.is_empty() {
        default
    } else {
        values[layer % values.len()]
    }
}

/// CSS `background-size`, `background-position`, and `background-repeat`
/// translated into paint's tiled background descriptor for layer `layer`.
pub fn ui_background_image_layout_at(style: &ComputedStyle, layer: usize) -> UIBackgroundImageLayout {
    image_layout(
        layer_value(&style.background_size, layer, BackgroundSize::default()),
        layer_value(
            &style.background_position,
            layer,
            acacia_ui_style::BackgroundPosition::default(),
        ),
        layer_value(
            &style.background_repeat,
            layer,
            acacia_ui_style::BackgroundRepeat::default(),
        ),
    )
}

/// CSS `background-size`, `background-position`, and `background-repeat`
/// for the top-most layer translated into paint's tiled background descriptor.
pub fn ui_background_image_layout(style: &ComputedStyle) -> UIBackgroundImageLayout {
    ui_background_image_layout_at(style, 0)
}

/// CSS `mask-size`, `mask-position`, and `mask-repeat` translated into paint's
/// tiled image descriptor.
pub fn ui_mask_image_layout(style: &ComputedStyle) -> UIBackgroundImageLayout {
    image_layout(style.mask_size, style.mask_position, style.mask_repeat)
}

pub fn ui_object_image_layout(style: &ComputedStyle) -> UIObjectImageLayout {
    UIObjectImageLayout {
        fit: style.object_fit,
        position: [
            ui_background_position_axis(style.object_position.x),
            ui_background_position_axis(style.object_position.y),
        ],
    }
}

/// The sampler policy an element's images are filtered with.
pub fn ui_image_sampler(value: UIImageSampler) -> UIImageSampler {
    value
}

pub fn image_quad(layout: &acacia_core::Rect, opacity: f32) -> UITextInstance {
    UITextInstance {
        position: [layout.x, layout.y],
        size: [layout.width, layout.height],
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        color: [1.0, 1.0, 1.0, opacity],
    }
}

impl crate::MountedUIInstance {
    /// Capture an image position using paint's fitted image size. `background`
    /// selects the CSS background; otherwise this reads replaced content.
    /// Metrics describe the last resolved frame; absent images use paint's
    /// unknown-size fallback. Runtime placement overrides remain authoritative.
    pub fn image_position(
        &self,
        world: &acacia_ecs::World,
        element: acacia_ui_api::UIElementId,
        background: bool,
        metrics: Option<&acacia_ui_paint::UIImageMetrics>,
    ) -> Result<[f32; 2], crate::UIHandleRefusal> {
        let index = self.resolve(world, element)?;
        let [width, height] = self
            .layout_size(world, index)
            .ok_or(crate::UIHandleRefusal::UnsupportedValue)?;
        let views = crate::ecs_dom::UIWorldViews::new(world);
        let view = views.tree(self);
        let style = view.style(index);
        let cb_width = containing_block_width(view, &self.layout_tree, index, width);
        let bounds = acacia_core::Rect {
            x: 0.,
            y: 0.,
            width,
            height,
        };
        if background {
            let natural = match style.background_image.first() {
                Some(BackgroundImage::Url(key)) => metrics.and_then(|m| m.asset_size(key)),
                _ => None,
            }
            .unwrap_or([0.; 2]);
            let origin = style
                .background_origin
                .first()
                .copied()
                .unwrap_or(acacia_ui_style::BackgroundBox::PaddingBox);
            let area = paint_box(style, origin, &bounds, cb_width).rect;
            Ok(ui_background_image_layout(style).position_offset(natural, [area.width, area.height]))
        } else {
            let natural = if let Some(source) = view.image_source(index) {
                metrics.and_then(|m| m.source_size(source))
            } else if view.tag(index) == "img" {
                view.value(index, "src")
                    .and_then(|key| metrics.and_then(|m| m.asset_size(key)))
            } else {
                None
            }
            .unwrap_or([0.; 2]);
            let area = content_paint_box(style, &bounds, cb_width).rect;
            Ok(ui_object_image_layout(style).position_offset(natural, [area.width, area.height]))
        }
    }
}
