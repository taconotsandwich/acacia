/// Largest encoded frame accepted by a transport.
pub const MAX_TRANSPORT_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Bytes added around every application payload by Acacia's native codec.
pub const NATIVE_CODEC_HEADER_BYTES: usize = 1 + 1 + 8 + 4;

/// Largest application payload that every supported transport can deliver.
///
/// The native codec adds [`NATIVE_CODEC_HEADER_BYTES`] before handing a frame
/// to QUIC, so accepting the transport ceiling as an application payload would
/// create a frame that the transport must reject.
pub const MAX_APPLICATION_PAYLOAD_BYTES: usize =
    MAX_TRANSPORT_FRAME_BYTES - NATIVE_CODEC_HEADER_BYTES;

const _: () = assert!(MAX_APPLICATION_PAYLOAD_BYTES <= i32::MAX as usize);
