use acacia_core::Asset;

use crate::{GraphViewAsset, RawGraphViewAsset};

const MAX_ASSET_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum GraphViewDecodeError {
    #[error("GraphView asset is {actual} bytes; the maximum is {maximum}")]
    AssetTooLarge { actual: usize, maximum: usize },
    #[error("GraphView payload could not be decoded: {0}")]
    Payload(#[from] acacia_binary::BinaryError),
    #[error("GraphView {field} string length {actual} exceeds {maximum}")]
    StringTooLong {
        field: &'static str,
        actual: usize,
        maximum: usize,
    },
    #[error("GraphView {field} count {actual} exceeds {maximum}")]
    TooManyItems {
        field: &'static str,
        actual: usize,
        maximum: usize,
    },
    #[error("GraphView {field} id must not be nil")]
    NilId { field: &'static str },
    #[error("GraphView element id {id} occurs more than once")]
    DuplicateElementId { id: uuid::Uuid },
    #[error("GraphView descriptor key for {field} is invalid: {key:?}")]
    InvalidDescriptorKey { field: &'static str, key: String },
    #[error("GraphView {field} contains a non-finite or negative geometry value")]
    InvalidGeometry { field: &'static str },
    #[error("GraphView {field} contains a non-finite color component")]
    InvalidColor { field: &'static str },
    #[error("GraphView {field} references missing or mismatched element {id}")]
    InvalidReference { field: &'static str, id: uuid::Uuid },
}

/// Decode and fully validate an immutable runtime graph presentation asset.
///
/// This is intentionally one-way. Encoding and topology construction are
/// available only from the build-side `acacia-graph-view-build` crate.
pub fn decode_graph_view_asset(bytes: &[u8]) -> Result<GraphViewAsset, GraphViewDecodeError> {
    if bytes.len() > MAX_ASSET_BYTES {
        return Err(GraphViewDecodeError::AssetTooLarge {
            actual: bytes.len(),
            maximum: MAX_ASSET_BYTES,
        });
    }
    let payload: RawGraphViewAsset =
        acacia_binary::typed_payload::decode(GraphViewAsset::TYPE_NAME, bytes)?;
    payload.try_into()
}
