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
        return (camera.width > 0 && camera.height > 0).then_some(camera);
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
    (width > 0 && height > 0).then_some(CameraViewportPixels {
        x,
        y,
        width,
        height,
    })
}

#[cfg(test)]
#[path = "tests/camera_rect/mod.rs"]
mod tests;
