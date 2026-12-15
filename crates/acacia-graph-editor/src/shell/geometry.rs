use acacia_core::Rect;
use std::fmt::Write;

use crate::graph_projection::{MinimapTransform, minimap_transform};
use acacia_ui_api::UiDocumentInstanceId;
use acacia_ui_script::{UICollectionRow, UiPresentationCommands};

pub(super) fn rect(commands: &mut UiPresentationCommands, document: UiDocumentInstanceId, prefix: &str, rect: Rect) {
    acacia_editor_ui::presentation::rect(commands, document, prefix, [rect.x, rect.y, rect.width, rect.height]);
}

pub(super) fn row_rect(row: UICollectionRow, rect: Rect) -> UICollectionRow {
    row.number("rect-x", f64::from(rect.x))
        .number("rect-y", f64::from(rect.y))
        .number("rect-w", f64::from(rect.width))
        .number("rect-h", f64::from(rect.height))
}

pub(super) fn row_color(row: UICollectionRow, color: [u8; 4]) -> UICollectionRow {
    row.number("r", f64::from(color[0]))
        .number("g", f64::from(color[1]))
        .number("b", f64::from(color[2]))
        .number("a", f64::from(color[3]) / 255.0)
}

/// Slint's minimap fit: `region` centred in the frame less its 6 px pad,
/// measured from the frame's outer top-left.
pub(super) fn minimap_fit(region: Rect, frame: [f32; 2]) -> MinimapTransform {
    let mut transform = minimap_transform(region, [frame[0] - 12.0, frame[1] - 12.0]);
    transform.offset[0] += 6.0;
    transform.offset[1] += 6.0;
    transform
}

pub(super) fn minimap_rect(transform: MinimapTransform, rect: Rect) -> Rect {
    Rect {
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
                let major =
                    ((column as f32 - origin[0] - 1.0) % 4.0 == 0.0) || ((row as f32 - origin[1] - 1.0) % 4.0 == 0.0);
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
