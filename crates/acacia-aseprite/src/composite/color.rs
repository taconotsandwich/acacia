use crate::{AsepriteDocument, AsepriteError, ColorMode, ColorProfile, PixelEncoding, PixelImage};

pub(super) fn decode_pixels(
    document: &AsepriteDocument,
    frame: usize,
    image: &PixelImage,
    background: bool,
) -> Result<Vec<u8>, AsepriteError> {
    let pixel_count =
        usize::try_from(u64::from(image.width) * u64::from(image.height)).map_err(|_| {
            AsepriteError::Limit {
                message: "decoded pixel count does not fit usize".to_string(),
            }
        })?;
    let rgba_length = pixel_count
        .checked_mul(4)
        .ok_or_else(|| AsepriteError::Limit {
            message: "decoded RGBA byte count overflow".to_string(),
        })?;
    let mut rgba = Vec::with_capacity(rgba_length);
    if matches!(image.encoding, PixelEncoding::Srgb) {
        if image.pixels.len() != rgba_length {
            return Err(AsepriteError::Import(
                "resolved sRGB image has an invalid byte length".to_string(),
            ));
        }
        rgba.clone_from(&image.pixels);
        convert_srgb_to_document(&document.header.color_profile, &mut rgba)?;
        return Ok(rgba);
    }
    match document.header.color_mode {
        ColorMode::Rgba => rgba.extend_from_slice(&image.pixels),
        ColorMode::Grayscale => {
            for pixel in image.pixels.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
            }
        }
        ColorMode::Indexed => {
            let palette = &document.frames[frame].palette;
            for index in &image.pixels {
                let entry = palette.get(usize::from(*index)).ok_or_else(|| {
                    AsepriteError::Import(format!(
                        "indexed pixel {index} is outside frame {frame} palette"
                    ))
                })?;
                let mut pixel = entry.rgba;
                if !background && *index == document.header.transparent_palette_index {
                    pixel[3] = 0;
                }
                rgba.extend_from_slice(&pixel);
            }
        }
    }
    Ok(rgba)
}

pub(super) fn decode_pixels_to_srgb(
    document: &AsepriteDocument,
    frame: usize,
    image: &PixelImage,
    background: bool,
) -> Result<Vec<u8>, AsepriteError> {
    if matches!(image.encoding, PixelEncoding::Srgb) {
        let expected = usize::try_from(u64::from(image.width) * u64::from(image.height) * 4)
            .map_err(|_| AsepriteError::Limit {
                message: "decoded RGBA byte count does not fit usize".to_string(),
            })?;
        if image.pixels.len() != expected {
            return Err(AsepriteError::Import(
                "resolved sRGB image has an invalid byte length".to_string(),
            ));
        }
        return Ok(image.pixels.clone());
    }
    let mut rgba = decode_pixels(document, frame, image, background)?;
    convert_document_to_srgb(&document.header.color_profile, &mut rgba)?;
    Ok(rgba)
}

pub(super) fn convert_document_to_srgb(
    profile: &ColorProfile,
    rgba: &mut Vec<u8>,
) -> Result<(), AsepriteError> {
    match profile {
        ColorProfile::None | ColorProfile::Srgb { fixed_gamma: None } => Ok(()),
        ColorProfile::Srgb {
            fixed_gamma: Some(gamma),
        } => {
            convert_fixed_gamma(rgba, *gamma);
            Ok(())
        }
        ColorProfile::Icc { data, .. } => {
            let source = moxcms::ColorProfile::new_from_slice(data).map_err(|error| {
                AsepriteError::Import(format!("embedded ICC profile is invalid: {error}"))
            })?;
            let destination = moxcms::ColorProfile::new_srgb();
            match source.color_space {
                moxcms::DataColorSpace::Rgb => {
                    transform_rgba(&source, &destination, rgba, "ICC-to-sRGB")
                }
                moxcms::DataColorSpace::Gray => {
                    transform_gray_to_rgba(&source, &destination, rgba, "ICC-to-sRGB")
                }
                color_space => Err(AsepriteError::Import(format!(
                    "embedded ICC profile uses unsupported color space {color_space:?}"
                ))),
            }
        }
    }
}

fn convert_srgb_to_document(
    profile: &ColorProfile,
    rgba: &mut Vec<u8>,
) -> Result<(), AsepriteError> {
    match profile {
        ColorProfile::None | ColorProfile::Srgb { fixed_gamma: None } => Ok(()),
        ColorProfile::Srgb {
            fixed_gamma: Some(gamma),
        } => {
            convert_srgb_to_fixed_gamma(rgba, *gamma);
            Ok(())
        }
        ColorProfile::Icc { data, .. } => {
            let source = moxcms::ColorProfile::new_srgb();
            let destination = moxcms::ColorProfile::new_from_slice(data).map_err(|error| {
                AsepriteError::Import(format!("embedded ICC profile is invalid: {error}"))
            })?;
            match destination.color_space {
                moxcms::DataColorSpace::Rgb => {
                    transform_rgba(&source, &destination, rgba, "sRGB-to-ICC")
                }
                moxcms::DataColorSpace::Gray => {
                    transform_rgba_to_gray(&source, &destination, rgba, "sRGB-to-ICC")
                }
                color_space => Err(AsepriteError::Import(format!(
                    "embedded ICC profile uses unsupported color space {color_space:?}"
                ))),
            }
        }
    }
}

fn transform_rgba(
    source: &moxcms::ColorProfile,
    destination: &moxcms::ColorProfile,
    rgba: &mut Vec<u8>,
    label: &str,
) -> Result<(), AsepriteError> {
    let transform = source
        .create_transform_8bit(
            moxcms::Layout::Rgba,
            destination,
            moxcms::Layout::Rgba,
            moxcms::TransformOptions::default(),
        )
        .map_err(|error| {
            AsepriteError::Import(format!("cannot construct {label} transform: {error}"))
        })?;
    let mut converted = vec![0u8; rgba.len()];
    transform
        .transform(rgba, &mut converted)
        .map_err(|error| AsepriteError::Import(format!("{label} transform failed: {error}")))?;
    *rgba = converted;
    Ok(())
}

fn transform_gray_to_rgba(
    source: &moxcms::ColorProfile,
    destination: &moxcms::ColorProfile,
    rgba: &mut Vec<u8>,
    label: &str,
) -> Result<(), AsepriteError> {
    let gray = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[0], pixel[3]])
        .collect::<Vec<_>>();
    let transform = source
        .create_transform_8bit(
            moxcms::Layout::GrayAlpha,
            destination,
            moxcms::Layout::Rgba,
            moxcms::TransformOptions::default(),
        )
        .map_err(|error| {
            AsepriteError::Import(format!("cannot construct {label} transform: {error}"))
        })?;
    let mut converted = vec![0u8; rgba.len()];
    transform
        .transform(&gray, &mut converted)
        .map_err(|error| AsepriteError::Import(format!("{label} transform failed: {error}")))?;
    *rgba = converted;
    Ok(())
}

fn transform_rgba_to_gray(
    source: &moxcms::ColorProfile,
    destination: &moxcms::ColorProfile,
    rgba: &mut Vec<u8>,
    label: &str,
) -> Result<(), AsepriteError> {
    let transform = source
        .create_transform_8bit(
            moxcms::Layout::Rgba,
            destination,
            moxcms::Layout::GrayAlpha,
            moxcms::TransformOptions::default(),
        )
        .map_err(|error| {
            AsepriteError::Import(format!("cannot construct {label} transform: {error}"))
        })?;
    let mut gray = vec![0u8; rgba.len() / 2];
    transform
        .transform(rgba, &mut gray)
        .map_err(|error| AsepriteError::Import(format!("{label} transform failed: {error}")))?;
    let converted = gray
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[0], pixel[0], pixel[0], pixel[1]])
        .collect();
    *rgba = converted;
    Ok(())
}

fn convert_fixed_gamma(rgba: &mut [u8], gamma: f32) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        for channel in &mut pixel[..3] {
            let linear = (*channel as f32 / 255.0).powf(gamma);
            let srgb = if linear <= 0.003_130_8 {
                linear * 12.92
            } else {
                1.055 * linear.powf(1.0 / 2.4) - 0.055
            };
            *channel = (srgb.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}

fn convert_srgb_to_fixed_gamma(rgba: &mut [u8], gamma: f32) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        for channel in &mut pixel[..3] {
            let srgb = *channel as f32 / 255.0;
            let linear = if srgb <= 0.040_45 {
                srgb / 12.92
            } else {
                ((srgb + 0.055) / 1.055).powf(2.4)
            };
            *channel = (linear.powf(1.0 / gamma).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}
