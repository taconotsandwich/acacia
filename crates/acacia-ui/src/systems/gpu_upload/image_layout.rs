use acacia_ui_paint::{
    UiBackgroundImageLayout, UiBackgroundPositionAxis, UiBackgroundRepeatStyle, UiBackgroundSize,
    UiBackgroundSizeValue, UiImageGpuInstance, UiImageLength,
};

pub(super) fn resolve_background_image_layout(
    instance: &mut UiImageGpuInstance,
    layout: UiBackgroundImageLayout,
    natural_size: [f32; 2],
) {
    let area = instance.size;
    let natural = [
        if natural_size[0] > 0.0 {
            natural_size[0]
        } else {
            area[0]
        },
        if natural_size[1] > 0.0 {
            natural_size[1]
        } else {
            area[1]
        },
    ];
    let (mut tile_size, automatic) = resolve_background_size(layout.size, area, natural);

    if layout.repeat[0] == UiBackgroundRepeatStyle::Round && tile_size[0] > 0.0 {
        let old_width = tile_size[0];
        let tile_count = (area[0] / old_width).round().max(1.0);
        tile_size[0] = area[0] / tile_count;
        if automatic[1] && layout.repeat[1] != UiBackgroundRepeatStyle::Round && old_width > 0.0 {
            tile_size[1] *= tile_size[0] / old_width;
        }
    }
    if layout.repeat[1] == UiBackgroundRepeatStyle::Round && tile_size[1] > 0.0 {
        let old_height = tile_size[1];
        let tile_count = (area[1] / old_height).round().max(1.0);
        tile_size[1] = area[1] / tile_count;
        if automatic[0] && layout.repeat[0] != UiBackgroundRepeatStyle::Round && old_height > 0.0 {
            tile_size[0] *= tile_size[1] / old_height;
        }
    }

    let positions = [
        resolve_background_position(layout.position[0], area[0], tile_size[0]),
        resolve_background_position(layout.position[1], area[1], tile_size[1]),
    ];
    for axis in 0..2 {
        let (origin, spacing, repeating) = resolve_background_repeat_axis(
            layout.repeat[axis],
            area[axis],
            tile_size[axis],
            positions[axis],
        );
        instance.tile_origin[axis] = origin;
        instance.tile_size[axis] = tile_size[axis];
        instance.tile_spacing[axis] = spacing;
        instance.repeat_mode[axis] = u32::from(repeating);
    }
}

fn resolve_background_size(
    size: UiBackgroundSize,
    area: [f32; 2],
    natural: [f32; 2],
) -> ([f32; 2], [bool; 2]) {
    match size {
        UiBackgroundSize::Cover | UiBackgroundSize::Contain => {
            if natural[0] <= 0.0 || natural[1] <= 0.0 {
                return (area, [true, true]);
            }
            let scale_x = area[0] / natural[0];
            let scale_y = area[1] / natural[1];
            let scale = if size == UiBackgroundSize::Cover {
                scale_x.max(scale_y)
            } else {
                scale_x.min(scale_y)
            };
            ([natural[0] * scale, natural[1] * scale], [false, false])
        }
        UiBackgroundSize::Explicit { width, height } => {
            let width = resolve_background_size_value(width, area[0]);
            let height = resolve_background_size_value(height, area[1]);
            let automatic = [width.is_none(), height.is_none()];
            let resolved = match (width, height) {
                (None, None) => natural,
                (Some(width), None) if natural[0] > 0.0 => [width, width * natural[1] / natural[0]],
                (None, Some(height)) if natural[1] > 0.0 => {
                    [height * natural[0] / natural[1], height]
                }
                (Some(width), None) => [width, natural[1]],
                (None, Some(height)) => [natural[0], height],
                (Some(width), Some(height)) => [width, height],
            };
            (resolved, automatic)
        }
    }
}

fn resolve_background_size_value(value: UiBackgroundSizeValue, basis: f32) -> Option<f32> {
    match value {
        UiBackgroundSizeValue::Auto => None,
        UiBackgroundSizeValue::Length(value) => Some(resolve_image_length(value, basis)),
    }
}

fn resolve_image_length(value: UiImageLength, basis: f32) -> f32 {
    match value {
        UiImageLength::Px(value) => value,
        UiImageLength::Percent(value) => basis * value / 100.0,
    }
}

fn resolve_background_position(position: UiBackgroundPositionAxis, area: f32, tile: f32) -> f32 {
    match position {
        UiBackgroundPositionAxis::Offset(UiImageLength::Px(value)) => value,
        UiBackgroundPositionAxis::Offset(UiImageLength::Percent(value)) => {
            (area - tile) * value / 100.0
        }
        UiBackgroundPositionAxis::Start(value) => resolve_image_length(value, area),
        UiBackgroundPositionAxis::End(value) => area - tile - resolve_image_length(value, area),
    }
}

fn resolve_background_repeat_axis(
    repeat: UiBackgroundRepeatStyle,
    area: f32,
    tile: f32,
    position: f32,
) -> (f32, f32, bool) {
    if area <= 0.0 || tile <= 0.0 {
        return (position, 0.0, false);
    }
    match repeat {
        UiBackgroundRepeatStyle::NoRepeat => (position, 0.0, false),
        UiBackgroundRepeatStyle::Repeat => (position, 0.0, true),
        UiBackgroundRepeatStyle::Round => (0.0, 0.0, true),
        UiBackgroundRepeatStyle::Space => {
            let count = (area / tile).floor();
            if count >= 2.0 {
                let spacing = (area - count * tile) / (count - 1.0);
                (0.0, spacing.max(0.0), true)
            } else {
                (position, 0.0, false)
            }
        }
    }
}
