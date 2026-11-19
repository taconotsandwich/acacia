use image::RgbImage;

type Colors = [[u8; 3]; 4];

// References are the authored RGB colors in generate_fixtures.py, independent
// of the decoder and the GPU's YUV conversion. Interiors avoid chroma edges.
pub const CAPTURES: [(&str, Colors); 3] = [
    ("playing", [[255, 0, 0], [255; 3], [0; 3], [255, 255, 0]]),
    ("seek", [[0, 255, 0], [255; 3], [0; 3], [255, 255, 0]]),
    (
        "replacement",
        [[0, 0, 255], [255; 3], [0; 3], [255, 0, 255]],
    ),
];

pub fn check(image: &RgbImage, colors: Colors) -> Result<(), String> {
    if image.width() < 512 || image.height() < 512 {
        return Err("capture does not contain the 512x512 video region".into());
    }
    for (index, expected) in colors.into_iter().enumerate() {
        let left = (index as u32 % 2) * 256 + 64;
        let top = (index as u32 / 2) * 256 + 64;
        for y in top..top + 128 {
            for x in left..left + 128 {
                let actual = image.get_pixel(x, y).0;
                if actual.iter().zip(expected).any(|(a, e)| a.abs_diff(e) > 12) {
                    return Err(format!(
                        "video pixel ({x},{y}): {actual:?}, expected {expected:?} +/-12"
                    ));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn content_check_rejects_blank_and_stale_frames() {
    let mut picture = RgbImage::new(512, 512);
    assert!(check(&picture, CAPTURES[0].1).is_err());
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        *pixel = image::Rgb(CAPTURES[0].1[((y / 256) * 2 + x / 256) as usize]);
    }
    assert!(check(&picture, CAPTURES[0].1).is_ok());
    assert!(check(&picture, CAPTURES[1].1).is_err());
    assert!(check(&picture, CAPTURES[2].1).is_err());
}
