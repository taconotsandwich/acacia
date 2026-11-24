use super::*;

/// An ATEX texture of `format` and `width` x `height` with one level, its
/// texels all `fill`.
fn atex(format: ImageFormat, width: u32, height: u32, fill: u8) -> Vec<u8> {
    let len = format.data_len_for_extent(width, height);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ATEX_MAGIC);
    bytes.extend_from_slice(&crate::ATEX_V1.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&format.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(len as u32).to_le_bytes());
    bytes.extend(std::iter::repeat_n(fill, len));
    bytes
}

#[test]
fn an_rgba8_atex_texture_decodes_as_it_was_baked() {
    let texture = decode_image(&atex(ImageFormat::Rgba8, 4, 2, 7)).expect("RGBA8 ATEX decodes");
    assert_eq!((texture.width, texture.height), (4, 2));
    assert_eq!(texture.format, ImageFormat::Rgba8);
    assert_eq!(texture.data, vec![7; 32]);
    assert!(texture.is_data_complete());
}

#[test]
fn a_block_compressed_atex_texture_is_refused() {
    let error = decode_image(&atex(ImageFormat::Bc7, 4, 4, 0))
        .expect_err("a compressed texture has no pixels to hand out");
    assert!(matches!(error, ImageDecodeError::Invalid(_)), "{error:?}");
    let message = error.to_string();
    assert!(message.contains("block-compressed"), "{message}");
    assert!(message.contains("Bc7"), "{message}");
}

#[test]
fn a_truncated_atex_texture_is_invalid() {
    let mut bytes = atex(ImageFormat::Rgba8, 4, 2, 7);
    bytes.truncate(bytes.len() - 1);
    let error = decode_image(&bytes).expect_err("a short mip must not decode");
    assert!(matches!(error, ImageDecodeError::Invalid(_)), "{error:?}");
    assert!(error.to_string().contains("truncated"), "{error}");
}

#[cfg(not(feature = "codecs"))]
#[test]
fn a_codec_less_build_names_the_missing_codecs_for_anything_but_atex() {
    let error = decode_image(b"\x89PNG\r\n\x1a\n").expect_err("no codec can read a PNG here");
    assert!(matches!(error, ImageDecodeError::NoCodecs), "{error:?}");
    let message = error.to_string();
    assert!(message.contains("runtime_codecs"), "{message}");
    assert!(message.contains("ATEX"), "{message}");
}

#[cfg(feature = "codecs")]
mod codecs {
    use super::*;

    /// A 4x2 image whose top row is red and bottom row blue, the right half
    /// of each half transparent.
    fn pixels() -> image::RgbaImage {
        image::RgbaImage::from_fn(4, 2, |x, y| {
            let alpha = if x < 2 { 255 } else { 128 };
            if y == 0 {
                image::Rgba([255, 0, 0, alpha])
            } else {
                image::Rgba([0, 0, 255, alpha])
            }
        })
    }

    fn encode(image: impl Into<image::DynamicImage>, format: image::ImageFormat) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image
            .into()
            .write_to(&mut bytes, format)
            .expect("the image encodes");
        bytes.into_inner()
    }

    #[test]
    fn a_png_decodes_to_its_exact_pixels() {
        let source = pixels();
        let texture =
            decode_image(&encode(source.clone(), image::ImageFormat::Png)).expect("a PNG decodes");
        assert_eq!((texture.width, texture.height), (4, 2));
        assert_eq!(texture.format, ImageFormat::Rgba8);
        assert_eq!(texture.data, source.into_raw());
        assert!(texture.is_data_complete());
    }

    #[test]
    fn a_grayscale_png_is_normalized_to_opaque_rgba8() {
        let gray = image::GrayImage::from_fn(3, 1, |x, _| image::Luma([x as u8 * 100]));
        let texture =
            decode_image(&encode(gray, image::ImageFormat::Png)).expect("a gray PNG decodes");
        assert_eq!(texture.format, ImageFormat::Rgba8);
        assert_eq!(
            texture.data,
            [[0, 0, 0, 255], [100, 100, 100, 255], [200, 200, 200, 255]].concat()
        );
    }

    #[test]
    fn a_bmp_and_a_jpeg_are_recognised_by_their_signature() {
        let opaque = image::DynamicImage::ImageRgba8(pixels()).into_rgb8();
        let bmp =
            decode_image(&encode(opaque.clone(), image::ImageFormat::Bmp)).expect("a BMP decodes");
        assert_eq!((bmp.width, bmp.height), (4, 2));
        assert_eq!(
            bmp.data,
            image::DynamicImage::ImageRgb8(opaque.clone())
                .into_rgba8()
                .into_raw()
        );

        let jpeg = decode_image(&encode(opaque, image::ImageFormat::Jpeg)).expect("a JPEG decodes");
        assert_eq!((jpeg.width, jpeg.height), (4, 2));
        assert_eq!(jpeg.format, ImageFormat::Rgba8);
        assert_eq!(jpeg.data.len(), 32);
        assert!(jpeg.data.chunks(4).all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn an_animated_gif_decodes_to_its_first_frame() {
        let solid = |color| image::Frame::new(image::RgbaImage::from_pixel(2, 2, color));
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            encoder
                .encode_frames([
                    solid(image::Rgba([0, 255, 0, 255])),
                    solid(image::Rgba([255, 0, 255, 255])),
                ])
                .expect("the GIF encodes");
        }
        let texture = decode_image(&bytes).expect("a GIF decodes");
        assert_eq!((texture.width, texture.height), (2, 2));
        assert_eq!(texture.data, [0, 255, 0, 255].repeat(4));
    }

    #[test]
    fn bytes_no_codec_recognises_are_invalid() {
        let error = decode_image(&[0xFF, 0xFE, 0x00, 0x01]).expect_err("noise is no image");
        assert!(matches!(error, ImageDecodeError::Invalid(_)), "{error:?}");
        assert!(error.to_string().contains("image decode error"), "{error}");
    }
}
