use crate::CameraViewportPixels;

/// The pixels a camera draws in its pass target. A pass writing the output
/// draws in the camera's viewport on it; an intermediate target holds only
/// `native`, the output rect the job renders, at the target's size.
pub fn camera_pass_rect(
    camera: CameraViewportPixels,
    native: (u32, u32, u32, u32),
    target: Option<(u32, u32)>,
) -> Option<CameraViewportPixels> {
    let Some((target_width, target_height)) = target else {
        let x0 = camera.x.max(native.0);
        let y0 = camera.y.max(native.1);
        let x1 = camera
            .x
            .saturating_add(camera.width)
            .min(native.0.saturating_add(native.2));
        let y1 = camera
            .y
            .saturating_add(camera.height)
            .min(native.1.saturating_add(native.3));
        let width = x1.saturating_sub(x0);
        let height = y1.saturating_sub(y0);
        return (width > 0 && height > 0).then_some(CameraViewportPixels {
            x: x0,
            y: y0,
            width,
            height,
        });
    };
    // Clip one axis of the camera to the native span, then scale it to the
    // target.
    let axis = |start: u32, size: u32, (origin, span): (u32, u32), target: u32| {
        let low = start.saturating_sub(origin).min(span);
        let high = (start + size).saturating_sub(origin).min(span);
        let scale = target as f64 / span.max(1) as f64;
        let low = ((low as f64 * scale).floor() as u32).min(target);
        let high = ((high as f64 * scale).ceil() as u32).min(target);
        (low, high.saturating_sub(low))
    };
    let (x, width) = axis(camera.x, camera.width, (native.0, native.2), target_width);
    let (y, height) = axis(camera.y, camera.height, (native.1, native.3), target_height);
    (width > 0 && height > 0).then_some(CameraViewportPixels { x, y, width, height })
}

#[cfg(test)]
#[path = "tests/camera_rect/mod.rs"]
mod tests;
