use acacia_editor::protocol;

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
pub(super) fn live_success_json(value: serde_json::Value) -> String {
    serde_json::to_string(&serde_json::json!({
        "value": value,
        "error": serde_json::Value::Null,
        "message": "",
        "refreshHints": [],
    }))
    .unwrap_or_else(|err| {
        protocol::session_error_json(&format!("failed to encode response: {err}"))
    })
}

/// A live-route error in the shared response envelope.
pub(super) fn live_error_json(message: &str) -> String {
    serde_json::to_string(&serde_json::json!({
        "value": serde_json::Value::Null,
        "error": serde_json::json!({ "kind": "State", "message": message }),
        "message": "",
        "refreshHints": [],
    }))
    .unwrap_or_else(|_| protocol::session_error_json(message))
}
