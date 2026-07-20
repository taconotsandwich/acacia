use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse, EditorHostValue};

/// Encode a tightly packed RGBA8 buffer as PNG bytes in memory.
pub(super) fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let buffer = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "pixel buffer size does not match the frame dimensions".to_string())?;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(buffer)
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|err| err.to_string())?;
    Ok(png.into_inner())
}

/// Wrap a live-route success value in the same `{value,error,message,refreshHints}`
/// envelope the host responses use, so every wire reply is uniform.
pub(super) fn live_success_response(value: serde_json::Value) -> EditorHostResponse {
    EditorHostResponse::success(Some(EditorHostValue::from_json(value)))
}

/// A live-route error in the shared response envelope.
pub(super) fn live_error_response(message: &str) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::State, message)
}
