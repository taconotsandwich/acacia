use acacia_ui_api::{UiBackgroundRepeatStyle, UiObjectFit};

use super::fit::{fit_size, has_proportions, place_axis, resolve_image_length};
use crate::instance::{UIBackgroundImageLayout, UIBackgroundSize, UIBackgroundSizeValue, UIImageGpuInstance};

pub(crate) fn resolved_background_tiles(
    layout: UIBackgroundImageLayout,
    natural_size: [f32; 2],
    area: [f32; 2],
) -> ([f32; 2], [f32; 2], [f32; 2], [u32; 2]) {
    let tile_size = background_tile_size(layout, natural_size, area);
    let positions = [
        place_axis(layout.position[0], area[0], tile_size[0]),
        place_axis(layout.position[1], area[1], tile_size[1]),
    ];
    let mut tile_origin = [0.0; 2];
    let mut tile_spacing = [0.0; 2];
    let mut repeat_mode = [0; 2];
    for axis in 0..2 {
        let (origin, spacing, repeating) =
            resolve_background_repeat_axis(layout.repeat[axis], area[axis], tile_size[axis], positions[axis]);
        tile_origin[axis] = origin;
        tile_spacing[axis] = spacing;
        repeat_mode[axis] = u32::from(repeating);
    }
    (tile_origin, tile_size, tile_spacing, repeat_mode)
}

pub(super) fn resolve_background_image_layout(
    instance: &mut UIImageGpuInstance,
    layout: UIBackgroundImageLayout,
    natural_size: [f32; 2],
) {
    let (tile_origin, tile_size, tile_spacing, repeat_mode) =
        resolved_background_tiles(layout, natural_size, instance.size);
    instance.tile_origin = tile_origin;
    instance.tile_size = tile_size;
    instance.tile_spacing = tile_spacing;
    instance.repeat_mode = repeat_mode;
}

impl UIBackgroundImageLayout {
    /// Used position in logical pixels before repetition distributes tiles.
    /// Uses the renderer's sizing, including round-repeat aspect adjustment.
    pub fn position_offset(self, natural: [f32; 2], area: [f32; 2]) -> [f32; 2] {
        super::fit::place(self.position, area, background_tile_size(self, natural, area))
    }

    /// Concrete tile dimensions in logical pixels across `area`.
    pub fn tile_size(self, natural: [f32; 2], area: [f32; 2]) -> [f32; 2] {
        background_tile_size(self, natural, area)
    }
}

fn background_tile_size(layout: UIBackgroundImageLayout, natural_size: [f32; 2], area: [f32; 2]) -> [f32; 2] {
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

    tile_size
}

fn resolve_background_size(size: UIBackgroundSize, area: [f32; 2], natural: [f32; 2]) -> ([f32; 2], [bool; 2]) {
    match size {
        // `background-size: cover` and `contain` are the same two words as
        // `object-fit: cover` and `contain`, so they are the same code: the fit
        // resolver decides, and this arm only reports that neither axis was
        // left automatic.
        UIBackgroundSize::Cover | UIBackgroundSize::Contain => {
            if !has_proportions(natural) {
                return (area, [true, true]);
            }
            let fit = if size == UIBackgroundSize::Cover {
                UiObjectFit::Cover
            } else {
                UiObjectFit::Contain
            };
            (fit_size(fit, area, natural), [false, false])
        }
        UIBackgroundSize::Explicit { width, height } => {
            let width = resolve_background_size_value(width, area[0]);
            let height = resolve_background_size_value(height, area[1]);
            let automatic = [width.is_none(), height.is_none()];
            let resolved = match (width, height) {
                (None, None) => natural,
                (Some(width), None) if natural[0] > 0.0 => [width, width * natural[1] / natural[0]],
                (None, Some(height)) if natural[1] > 0.0 => [height * natural[0] / natural[1], height],
                (Some(width), None) => [width, natural[1]],
                (None, Some(height)) => [natural[0], height],
                (Some(width), Some(height)) => [width, height],
            };
            (resolved, automatic)
        }
    }
}

fn resolve_background_size_value(value: UIBackgroundSizeValue, basis: f32) -> Option<f32> {
    match value {
        UIBackgroundSizeValue::Auto => None,
        UIBackgroundSizeValue::Length(value) => Some(resolve_image_length(value, basis)),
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
