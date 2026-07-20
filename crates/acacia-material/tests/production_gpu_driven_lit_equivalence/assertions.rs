use super::*;

type PixelReader = Box<dyn Fn(&[u8], u32, u32) -> [u8; 4]>;
type PixelProjector = Box<dyn Fn(Vec3) -> (u32, u32)>;
type PixelHelpers = (PixelReader, PixelProjector, [u8; 4]);

pub(super) fn pixel_helpers() -> PixelHelpers {
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;
    let view_proj = scene_view_proj();
    let at = move |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let project = move |world_pos: Vec3| -> (u32, u32) {
        let clip = view_proj * world_pos.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let sx = ((ndc.x * 0.5 + 0.5) * width as f32).round() as i32;
        let sy = ((0.5 - ndc.y * 0.5) * height as f32).round() as i32;
        (
            sx.clamp(0, width as i32 - 1) as u32,
            sy.clamp(0, height as i32 - 1) as u32,
        )
    };
    let clear_rgba = [
        (CLEAR_COLOR.r * 255.0).round() as u8,
        (CLEAR_COLOR.g * 255.0).round() as u8,
        (CLEAR_COLOR.b * 255.0).round() as u8,
        255,
    ];
    (Box::new(at), Box::new(project), clear_rgba)
}

/// Byte-for-byte framebuffer equality with a helpful first-diff message.
pub(super) fn assert_byte_identical(legacy: &[u8], other: &[u8], label: &str) {
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;
    assert_eq!(
        legacy.len(),
        other.len(),
        "{label}: framebuffer sizes match"
    );
    let at = |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let mut first_diff: Option<(u32, u32, [u8; 4], [u8; 4])> = None;
    let mut diff_count = 0u64;
    for y in 0..height {
        for x in 0..width {
            let a = at(legacy, x, y);
            let b = at(other, x, y);
            if a != b {
                diff_count += 1;
                if first_diff.is_none() {
                    first_diff = Some((x, y, a, b));
                }
            }
        }
    }
    assert!(
        first_diff.is_none(),
        "{label}: differ at {diff_count} pixel(s); first at {:?} (legacy={:?}, other={:?})",
        first_diff.map(|d| (d.0, d.1)),
        first_diff.map(|d| d.2),
        first_diff.map(|d| d.3),
    );
}
