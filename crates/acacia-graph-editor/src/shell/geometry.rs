use std::fmt::Write;

use crate::graph_projection::{GraphRect, MinimapTransform, minimap_transform};
use acacia_ui::script::UiPresentationCommands;
use acacia_ui_api::{
    UiElementId, UiLengthPercentage, UiPosition2, UiPropertyValue, UiPropertyValueData,
    UiTransformList, UiTransformOp, UiTransformOpData, UiTransformScale,
};

pub(super) fn length(
    commands: &mut UiPresentationCommands,
    element: UiElementId,
    name: &str,
    value: f32,
) {
    commands.set(
        element,
        acacia_ui_style::longhand_id(name).unwrap(),
        UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
            UiLengthPercentage::px(value),
        )),
    );
}

pub(super) fn percent(
    commands: &mut UiPresentationCommands,
    element: UiElementId,
    name: &str,
    value: f32,
) {
    commands.set(
        element,
        acacia_ui_style::longhand_id(name).unwrap(),
        UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
            UiLengthPercentage::percent(value),
        )),
    );
}

pub(super) fn rect(commands: &mut UiPresentationCommands, element: UiElementId, rect: GraphRect) {
    for (name, value) in [
        ("left", rect.x),
        ("top", rect.y),
        ("width", rect.width),
        ("height", rect.height),
    ] {
        length(commands, element, name, value);
    }
}

pub(super) fn color(
    commands: &mut UiPresentationCommands,
    element: UiElementId,
    name: &str,
    color: [u8; 4],
) {
    commands.set(
        element,
        acacia_ui_style::longhand_id(name).unwrap(),
        UiPropertyValue::new(UiPropertyValueData::Color(
            color.map(|channel| f32::from(channel) / 255.0),
        )),
    );
}

pub(super) fn transform(
    commands: &mut UiPresentationCommands,
    element: UiElementId,
    pan: [f32; 2],
    zoom: f32,
) {
    let value = commands.style_value(|arena| {
        let operations = arena.push_slice(&[
            UiTransformOp::new(UiTransformOpData::Translate(UiPosition2::new(
                UiLengthPercentage::px(pan[0]),
                UiLengthPercentage::px(pan[1]),
            ))),
            UiTransformOp::new(UiTransformOpData::Scale(UiTransformScale {
                x: zoom,
                y: zoom,
            })),
        ]);
        UiPropertyValue::new(UiPropertyValueData::TransformList(UiTransformList {
            operations,
        }))
    });
    commands.set(
        element,
        acacia_ui_style::longhand_id("transform").unwrap(),
        value,
    );
}

/// Slint's minimap fit: `region` centred in the frame less its 6 px pad,
/// measured from the frame's outer top-left.
pub(super) fn minimap_fit(region: GraphRect, frame: [f32; 2]) -> MinimapTransform {
    let mut transform = minimap_transform(region, [frame[0] - 12.0, frame[1] - 12.0]);
    transform.offset[0] += 6.0;
    transform.offset[1] += 6.0;
    transform
}

pub(super) fn minimap_rect(transform: MinimapTransform, rect: GraphRect) -> GraphRect {
    GraphRect {
        x: transform.offset[0] + (rect.x - transform.region.x) * transform.scale,
        y: transform.offset[1] + (rect.y - transform.region.y) * transform.scale,
        width: rect.width * transform.scale,
        height: rect.height * transform.scale,
    }
}

pub(super) struct GridPath {
    pub key: &'static str,
    pub path: String,
    pub color: [u8; 4],
}

/// Two screen-space octaves keep the original two-pixel dots at every zoom.
pub(super) fn grid_paths(pan: [f32; 2], zoom: f32, size: [f32; 2]) -> Vec<GridPath> {
    let mut spacing = 24.0 * zoom;
    while spacing < 16.0 {
        spacing *= 2.0;
    }
    let fine_alpha = ((spacing - 16.0) / 8.0).clamp(0.0, 1.0);
    let mut paths = Vec::new();
    for (step, alpha, keys) in [
        (spacing * 2.0, 1.0, ["coarse-minor", "coarse-major"]),
        (spacing, fine_alpha, ["fine-minor", "fine-major"]),
    ] {
        let mut dots = [String::new(), String::new()];
        let origin = pan.map(|axis| (axis / step).floor());
        let offset = [pan[0] - origin[0] * step, pan[1] - origin[1] * step];
        for row in 0..(size[1] / step).ceil() as i32 + 2 {
            for column in 0..(size[0] / step).ceil() as i32 + 2 {
                let major = ((column as f32 - origin[0] - 1.0) % 4.0 == 0.0)
                    || ((row as f32 - origin[1] - 1.0) % 4.0 == 0.0);
                let x = offset[0] + (column - 1) as f32 * step + 1.0;
                let y = offset[1] + (row - 1) as f32 * step + 1.0;
                // A tiny round-capped segment paints the circular dot.
                write!(dots[usize::from(major)], "M{x} {y}h0.001 ").unwrap();
            }
        }
        for ((path, key), shade) in dots.into_iter().zip(keys).zip([20, 31]) {
            paths.push(GridPath {
                key,
                path,
                color: [shade, shade, shade, (alpha * 255.0).round() as u8],
            });
        }
    }
    paths
}
