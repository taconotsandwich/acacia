use crate::ServerHttpRequest;

pub const HTTP_REQUEST_FRAME_MAGIC: [u8; 4] = *b"AHRQ";
pub const HTTP_REQUEST_FRAME_VERSION: u16 = 0;
pub const HTTP_RESPONSE_HEADER_FRAME_MAGIC: [u8; 4] = *b"AHRS";
pub const HTTP_RESPONSE_HEADER_FRAME_VERSION: u16 = 0;
const FIXED_HEADER_LEN: usize = 64;

pub(crate) fn encoded_request_len(request: &ServerHttpRequest) -> usize {
    FIXED_HEADER_LEN
        .saturating_add(request.method.as_str().len())
        .saturating_add(request.target.len())
        .saturating_add(request.remote_address.to_string().len())
        .saturating_add(
            request
                .headers
                .inner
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

pub(crate) fn encode_request(request: &ServerHttpRequest, output: &mut [u8]) -> usize {
    let required = encoded_request_len(request);
    debug_assert!(output.len() >= required);
    let remote = request.remote_address.to_string();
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
    for (name, value) in &request.headers.inner {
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

fn remaining_timeout_millis(request: &ServerHttpRequest) -> u64 {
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
