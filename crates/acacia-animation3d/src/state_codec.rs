use crate::components::AnimationStateError;
use serde::Serialize;

pub(crate) fn identity<T: Serialize>(value: &T) -> Result<u128, AnimationStateError> {
    acacia_binary::typed_payload::encode("acacia.animation.state.identity", value)
        .map(|bytes| xxhash_rust::xxh3::xxh3_128(&bytes))
        .map_err(|error| AnimationStateError::Invalid(error.to_string()))
}
