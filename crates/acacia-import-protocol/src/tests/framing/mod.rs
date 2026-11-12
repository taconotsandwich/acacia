use super::*;
use crate::{SessionToken, WorkerHello};

fn framed(payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(payload.len() + 4);
    bytes.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

#[test]
fn hello_has_the_same_strict_length_prefixed_framing() {
    let hello = WorkerHello::new(SessionToken::new([3; 32]), 81);
    let mut encoded = Vec::new();
    write_worker_hello(&mut encoded, &hello).unwrap();
    assert_eq!(read_worker_hello(&mut encoded.as_slice()).unwrap(), hello);
}

#[test]
fn session_token_is_one_length_prefixed_frame() {
    let token = SessionToken::new([0xab; 32]);
    let mut encoded = Vec::new();
    write_session_token(&mut encoded, &token).unwrap();
    let length = u32::from_be_bytes(encoded[..4].try_into().unwrap()) as usize;
    assert_eq!(length, encoded.len() - 4);
    let mut reader = encoded.as_slice();
    assert_eq!(read_session_token(&mut reader).unwrap(), token);
    assert!(reader.is_empty(), "the token frame is read exactly");
}

#[test]
fn a_short_session_token_frame_is_rejected() {
    let short = framed(b"[1,2,3]");
    assert!(matches!(
        read_session_token(&mut short.as_slice()),
        Err(FrameError::Decode(_))
    ));
}

#[test]
fn empty_and_oversized_frames_are_rejected_before_json_decode() {
    assert!(matches!(
        read_worker_frame(&mut 0_u32.to_be_bytes().as_slice()),
        Err(FrameError::Empty)
    ));

    let oversized = (MAX_FRAME_BYTES as u32 + 1).to_be_bytes();
    assert!(matches!(
        read_worker_frame(&mut oversized.as_slice()),
        Err(FrameError::TooLarge { .. })
    ));
}

#[test]
fn unknown_fields_and_trailing_values_are_rejected() {
    let unknown = framed(br#"{"ready":{"catalog":{"importers":[]},"unexpected":true}}"#);
    assert!(matches!(
        read_worker_frame(&mut unknown.as_slice()),
        Err(FrameError::Decode(_))
    ));

    let trailing = framed(br#"{"fatal":{"message":"broken"}}{}"#);
    assert!(matches!(
        read_worker_frame(&mut trailing.as_slice()),
        Err(FrameError::Decode(_))
    ));
}

#[test]
fn truncated_payload_is_an_io_failure() {
    let mut bytes = 10_u32.to_be_bytes().to_vec();
    bytes.extend_from_slice(b"short");
    assert!(matches!(
        read_worker_frame(&mut bytes.as_slice()),
        Err(FrameError::Io(_))
    ));
}
