use std::io::{Read, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

use acacia_asset::{ImporterRequest, ImporterResponse};

use crate::{CoordinatorFrame, SessionToken, WorkerFrame, WorkerHello};

pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("import protocol I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("import protocol frame is empty")]
    Empty,
    #[error("import protocol frame is {actual} bytes; maximum is {maximum}")]
    TooLarge { actual: usize, maximum: usize },
    #[error("could not encode import protocol frame: {0}")]
    Encode(serde_json::Error),
    #[error("could not decode import protocol frame: {0}")]
    Decode(serde_json::Error),
}

/// The coordinator's first frame on the worker's stdin: the session token the
/// worker echoes in its hello. It travels on the pipe only the coordinator
/// holds, so it is never in the worker's environment or command line.
pub fn write_session_token(
    writer: &mut impl Write,
    token: &SessionToken,
) -> Result<(), FrameError> {
    write_json_frame(writer, token)
}

pub fn read_session_token(reader: &mut impl Read) -> Result<SessionToken, FrameError> {
    read_json_frame(reader)
}

pub fn write_worker_hello(writer: &mut impl Write, hello: &WorkerHello) -> Result<(), FrameError> {
    write_json_frame(writer, hello)
}

pub fn read_worker_hello(reader: &mut impl Read) -> Result<WorkerHello, FrameError> {
    read_json_frame(reader)
}

pub fn write_coordinator_frame(
    writer: &mut impl Write,
    frame: &CoordinatorFrame,
) -> Result<(), FrameError> {
    write_json_frame(writer, frame)
}

pub fn read_coordinator_frame(reader: &mut impl Read) -> Result<CoordinatorFrame, FrameError> {
    read_json_frame(reader)
}

pub fn write_worker_frame(writer: &mut impl Write, frame: &WorkerFrame) -> Result<(), FrameError> {
    write_json_frame(writer, frame)
}

pub fn read_worker_frame(reader: &mut impl Read) -> Result<WorkerFrame, FrameError> {
    read_json_frame(reader)
}

pub fn encode_importer_request(request: &ImporterRequest) -> Result<Vec<u8>, FrameError> {
    encode_json_payload(request)
}

pub fn decode_importer_request(payload: &[u8]) -> Result<ImporterRequest, FrameError> {
    decode_json_payload(payload)
}

pub fn encode_importer_response(response: &ImporterResponse) -> Result<Vec<u8>, FrameError> {
    encode_json_payload(response)
}

pub fn decode_importer_response(payload: &[u8]) -> Result<ImporterResponse, FrameError> {
    decode_json_payload(payload)
}

fn write_json_frame<T: Serialize>(writer: &mut impl Write, value: &T) -> Result<(), FrameError> {
    let payload = encode_json_payload(value)?;
    let length = u32::try_from(payload.len()).map_err(|_| FrameError::TooLarge {
        actual: payload.len(),
        maximum: MAX_FRAME_BYTES,
    })?;
    writer.write_all(&length.to_be_bytes())?;
    writer.write_all(&payload)?;
    writer.flush()?;
    Ok(())
}

fn encode_json_payload<T: Serialize>(value: &T) -> Result<Vec<u8>, FrameError> {
    let payload = serde_json::to_vec(value).map_err(FrameError::Encode)?;
    if payload.is_empty() {
        return Err(FrameError::Empty);
    }
    if payload.len() > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge {
            actual: payload.len(),
            maximum: MAX_FRAME_BYTES,
        });
    }
    Ok(payload)
}

fn read_json_frame<T: DeserializeOwned>(reader: &mut impl Read) -> Result<T, FrameError> {
    let mut length_bytes = [0_u8; 4];
    reader.read_exact(&mut length_bytes)?;
    let length = u32::from_be_bytes(length_bytes) as usize;
    if length == 0 {
        return Err(FrameError::Empty);
    }
    if length > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge {
            actual: length,
            maximum: MAX_FRAME_BYTES,
        });
    }

    let mut payload = vec![0_u8; length];
    reader.read_exact(&mut payload)?;
    decode_json_payload(&payload)
}

fn decode_json_payload<T: DeserializeOwned>(payload: &[u8]) -> Result<T, FrameError> {
    if payload.is_empty() {
        return Err(FrameError::Empty);
    }
    if payload.len() > MAX_FRAME_BYTES {
        return Err(FrameError::TooLarge {
            actual: payload.len(),
            maximum: MAX_FRAME_BYTES,
        });
    }
    let mut deserializer = serde_json::Deserializer::from_slice(payload);
    let value = T::deserialize(&mut deserializer).map_err(FrameError::Decode)?;
    deserializer.end().map_err(FrameError::Decode)?;
    Ok(value)
}

#[cfg(test)]
#[path = "tests/framing/mod.rs"]
mod tests;
