use crate::RuntimeError;

pub(super) async fn fetch_text(url: &str) -> Result<String, RuntimeError> {
    String::from_utf8(fetch_bytes(url).await?).map_err(RuntimeError::from)
}

pub(super) async fn fetch_optional_bytes(url: &str) -> Result<Option<Vec<u8>>, RuntimeError> {
    let response = fetch_response(url).await?;
    if response.status() == 404 {
        return Ok(None);
    }
    if !response.ok() {
        return Err(RuntimeError::Web(format!(
            "fetch {url} failed with HTTP {}",
            response.status()
        )));
    }
    response_bytes(url, response).await.map(Some)
}

pub(super) async fn fetch_bytes(url: &str) -> Result<Vec<u8>, RuntimeError> {
    let response = fetch_response(url).await?;
    if !response.ok() {
        return Err(RuntimeError::Web(format!(
            "fetch {url} failed with HTTP {}",
            response.status()
        )));
    }
    response_bytes(url, response).await
}

async fn fetch_response(url: &str) -> Result<web_sys::Response, RuntimeError> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window()
        .ok_or_else(|| RuntimeError::Web("browser window is unavailable".to_string()))?;
    let response_value = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(js_error)?;
    response_value
        .dyn_into()
        .map_err(|err| RuntimeError::Web(format!("fetch {url} returned {err:?}")))
}

async fn response_bytes(url: &str, response: web_sys::Response) -> Result<Vec<u8>, RuntimeError> {
    use wasm_bindgen_futures::JsFuture;

    let buffer = JsFuture::from(
        response
            .array_buffer()
            .map_err(|err| RuntimeError::Web(format!("failed to read {url}: {err:?}")))?,
    )
    .await
    .map_err(js_error)?;
    let bytes = js_sys::Uint8Array::new(&buffer);
    let mut out = vec![0u8; bytes.length() as usize];
    bytes.copy_to(&mut out);
    Ok(out)
}

fn js_error(value: wasm_bindgen::JsValue) -> RuntimeError {
    RuntimeError::Web(format!("{value:?}"))
}
