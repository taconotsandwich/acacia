use acacia_http_server::{
    HTTP_RESPONSE_HEADER_FRAME_MAGIC, HTTP_RESPONSE_HEADER_FRAME_VERSION, HeaderMap, HeaderName, HeaderValue,
    HttpServerError,
};

pub(crate) fn decode_response_headers(input: &[u8], max_headers: usize) -> Result<HeaderMap, HttpServerError> {
    let mut reader = Reader::new(input);
    if reader.bytes(4)? != HTTP_RESPONSE_HEADER_FRAME_MAGIC {
        return Err(HttpServerError::InvalidResponse(
            "invalid response header frame magic".to_owned(),
        ));
    }
    let version = reader.u16()?;
    if version != HTTP_RESPONSE_HEADER_FRAME_VERSION {
        return Err(HttpServerError::InvalidResponse(format!(
            "response header frame: unsupported version {version}; expected {HTTP_RESPONSE_HEADER_FRAME_VERSION}"
        )));
    }
    if reader.u16()? != 0 {
        return Err(HttpServerError::InvalidResponse(
            "response header frame reserved bits must be zero".to_owned(),
        ));
    }
    let count = reader.u32()? as usize;
    if count > max_headers {
        return Err(HttpServerError::InvalidResponse(format!(
            "response has more than {max_headers} headers"
        )));
    }
    if count > reader.remaining() / 8 {
        return Err(HttpServerError::InvalidResponse(
            "response header count exceeds frame length".to_owned(),
        ));
    }
    let mut headers = HeaderMap::with_capacity(count);
    for _ in 0..count {
        let name_len = reader.u32()? as usize;
        let value_len = reader.u32()? as usize;
        let name = HeaderName::from_bytes(reader.bytes(name_len)?)
            .map_err(|error| HttpServerError::InvalidResponse(format!("invalid response header name: {error}")))?;
        let value = HeaderValue::from_bytes(reader.bytes(value_len)?)
            .map_err(|error| HttpServerError::InvalidResponse(format!("invalid response header value: {error}")))?;
        headers.append(name, value);
    }
    if !reader.is_empty() {
        return Err(HttpServerError::InvalidResponse(
            "response header frame has trailing bytes".to_owned(),
        ));
    }
    Ok(headers)
}

struct Reader<'a> {
    input: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self { input, offset: 0 }
    }

    fn u32(&mut self) -> Result<u32, HttpServerError> {
        let bytes: [u8; 4] = self
            .bytes(4)?
            .try_into()
            .expect("reader returned an exact four-byte slice");
        Ok(u32::from_le_bytes(bytes))
    }

    fn u16(&mut self) -> Result<u16, HttpServerError> {
        let bytes: [u8; 2] = self
            .bytes(2)?
            .try_into()
            .expect("reader returned an exact two-byte slice");
        Ok(u16::from_le_bytes(bytes))
    }

    fn bytes(&mut self, len: usize) -> Result<&'a [u8], HttpServerError> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or_else(|| HttpServerError::InvalidResponse("response header frame length overflow".to_owned()))?;
        let bytes = self
            .input
            .get(self.offset..end)
            .ok_or_else(|| HttpServerError::InvalidResponse("truncated response header frame".to_owned()))?;
        self.offset = end;
        Ok(bytes)
    }

    fn is_empty(&self) -> bool {
        self.offset == self.input.len()
    }

    fn remaining(&self) -> usize {
        self.input.len() - self.offset
    }
}

#[cfg(test)]
#[path = "tests/response.rs"]
mod tests;
