#[cfg(any(feature = "ffi", test))]
use http::{HeaderMap, HeaderName, HeaderValue};

#[cfg(any(feature = "ffi", test))]
use crate::HttpError;
use crate::HttpRequest;

pub const HTTP_REQUEST_FRAME_MAGIC: [u8; 4] = *b"AHRQ";
pub const HTTP_REQUEST_FRAME_VERSION: u16 = 2;
pub const HTTP_RESPONSE_HEADER_FRAME_MAGIC: [u8; 4] = *b"AHRS";
pub const HTTP_RESPONSE_HEADER_FRAME_VERSION: u16 = 1;
const FIXED_HEADER_LEN: usize = 64;

pub(crate) fn encoded_request_len(request: &HttpRequest) -> usize {
    FIXED_HEADER_LEN
        .saturating_add(request.method.as_str().len())
        .saturating_add(request.target.len())
        .saturating_add(request.remote_addr.to_string().len())
        .saturating_add(
            request
                .headers
                .iter()
                .map(|(name, value)| {
                    8usize
                        .saturating_add(name.as_str().len())
                        .saturating_add(value.as_bytes().len())
                })
                .sum::<usize>(),
        )
        .saturating_add(
            request
                .params
                .iter()
                .map(|param| {
                    8usize
                        .saturating_add(param.name.len())
                        .saturating_add(param.value.len())
                })
                .sum::<usize>(),
        )
        .saturating_add(request.body.len())
}

pub(crate) fn encode_request(request: &HttpRequest, output: &mut [u8]) -> usize {
    let required = encoded_request_len(request);
    debug_assert!(output.len() >= required);
    let remote = request.remote_addr.to_string();
    let mut writer = Writer::new(output);
    writer.bytes(&HTTP_REQUEST_FRAME_MAGIC);
    writer.u16(HTTP_REQUEST_FRAME_VERSION);
    writer.u8(request.execution as u8);
    writer.u8(0);
    writer.u64(request.generation);
    writer.u64(request.request_id);
    writer.u64(request.route_id.0);
    writer.u64(remaining_timeout_millis(request));
    writer.u32(request.method.as_str().len() as u32);
    writer.u32(request.target.len() as u32);
    writer.u32(remote.len() as u32);
    writer.u32(request.headers.len() as u32);
    writer.u32(request.params.len() as u32);
    writer.u32(request.body.len() as u32);
    writer.bytes(request.method.as_str().as_bytes());
    writer.bytes(request.target.as_bytes());
    writer.bytes(remote.as_bytes());
    for (name, value) in &request.headers {
        writer.u32(name.as_str().len() as u32);
        writer.u32(value.as_bytes().len() as u32);
        writer.bytes(name.as_str().as_bytes());
        writer.bytes(value.as_bytes());
    }
    for param in &request.params {
        writer.u32(param.name.len() as u32);
        writer.u32(param.value.len() as u32);
        writer.bytes(param.name.as_bytes());
        writer.bytes(param.value.as_bytes());
    }
    writer.bytes(&request.body);
    required
}

fn remaining_timeout_millis(request: &HttpRequest) -> u64 {
    let remaining = request.remaining_time();
    if remaining.is_zero() {
        return 0;
    }
    let whole_millis = remaining.as_millis();
    let rounded_millis = if remaining.subsec_nanos().is_multiple_of(1_000_000) {
        whole_millis
    } else {
        whole_millis.saturating_add(1)
    };
    rounded_millis.min(u64::MAX as u128) as u64
}

#[cfg(any(feature = "ffi", test))]
pub(crate) fn decode_response_headers(
    input: &[u8],
    max_headers: usize,
) -> Result<HeaderMap, HttpError> {
    let mut reader = Reader::new(input);
    if reader.bytes(4)? != HTTP_RESPONSE_HEADER_FRAME_MAGIC {
        return Err(HttpError::InvalidResponse(
            "invalid response header frame magic".to_owned(),
        ));
    }
    if reader.u16()? != HTTP_RESPONSE_HEADER_FRAME_VERSION {
        return Err(HttpError::InvalidResponse(
            "unsupported response header frame version".to_owned(),
        ));
    }
    if reader.u16()? != 0 {
        return Err(HttpError::InvalidResponse(
            "response header frame reserved bits must be zero".to_owned(),
        ));
    }
    let count = reader.u32()? as usize;
    if count > max_headers {
        return Err(HttpError::InvalidResponse(format!(
            "response has more than {max_headers} headers"
        )));
    }
    if count > reader.remaining() / 8 {
        return Err(HttpError::InvalidResponse(
            "response header count exceeds frame length".to_owned(),
        ));
    }
    let mut headers = HeaderMap::with_capacity(count);
    for _ in 0..count {
        let name_len = reader.u32()? as usize;
        let value_len = reader.u32()? as usize;
        let name = HeaderName::from_bytes(reader.bytes(name_len)?).map_err(|error| {
            HttpError::InvalidResponse(format!("invalid response header name: {error}"))
        })?;
        let value = HeaderValue::from_bytes(reader.bytes(value_len)?).map_err(|error| {
            HttpError::InvalidResponse(format!("invalid response header value: {error}"))
        })?;
        headers.append(name, value);
    }
    if !reader.is_empty() {
        return Err(HttpError::InvalidResponse(
            "response header frame has trailing bytes".to_owned(),
        ));
    }
    Ok(headers)
}

struct Writer<'a> {
    output: &'a mut [u8],
    offset: usize,
}

impl<'a> Writer<'a> {
    fn new(output: &'a mut [u8]) -> Self {
        Self { output, offset: 0 }
    }

    fn u8(&mut self, value: u8) {
        self.bytes(&[value]);
    }

    fn u16(&mut self, value: u16) {
        self.bytes(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.bytes(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    fn bytes(&mut self, value: &[u8]) {
        let end = self.offset + value.len();
        self.output[self.offset..end].copy_from_slice(value);
        self.offset = end;
    }
}

#[cfg(any(feature = "ffi", test))]
struct Reader<'a> {
    input: &'a [u8],
    offset: usize,
}

#[cfg(any(feature = "ffi", test))]
impl<'a> Reader<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self { input, offset: 0 }
    }

    fn u32(&mut self) -> Result<u32, HttpError> {
        let bytes: [u8; 4] = self
            .bytes(4)?
            .try_into()
            .expect("reader returned an exact four-byte slice");
        Ok(u32::from_le_bytes(bytes))
    }

    fn u16(&mut self) -> Result<u16, HttpError> {
        let bytes: [u8; 2] = self
            .bytes(2)?
            .try_into()
            .expect("reader returned an exact two-byte slice");
        Ok(u16::from_le_bytes(bytes))
    }

    fn bytes(&mut self, len: usize) -> Result<&'a [u8], HttpError> {
        let end = self.offset.checked_add(len).ok_or_else(|| {
            HttpError::InvalidResponse("response header frame length overflow".to_owned())
        })?;
        let bytes = self.input.get(self.offset..end).ok_or_else(|| {
            HttpError::InvalidResponse("truncated response header frame".to_owned())
        })?;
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
mod tests {
    use super::*;

    #[test]
    fn decodes_repeated_response_headers() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&HTTP_RESPONSE_HEADER_FRAME_MAGIC);
        bytes.extend_from_slice(&HTTP_RESPONSE_HEADER_FRAME_VERSION.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());
        for value in [b"one".as_slice(), b"two".as_slice()] {
            bytes.extend_from_slice(&6u32.to_le_bytes());
            bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
            bytes.extend_from_slice(b"x-test");
            bytes.extend_from_slice(value);
        }
        let headers = decode_response_headers(&bytes, 2).unwrap();
        assert_eq!(headers.get_all("x-test").iter().count(), 2);
        assert!(matches!(
            decode_response_headers(&bytes, 1),
            Err(HttpError::InvalidResponse(_))
        ));
    }
}
