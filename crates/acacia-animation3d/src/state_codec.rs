use crate::components::AnimationStateError;
use serde::{Serialize, Serializer};
use std::collections::{BTreeMap, HashMap};

/// Runtime lookup tables retain their normal representation. Their wire order is
/// canonical, so allocator/hash seeds do not affect snapshot bytes or identities.
pub(crate) fn ordered_map<K: Serialize + Ord, V: Serialize, S: Serializer>(
    map: &HashMap<K, V>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    map.iter().collect::<BTreeMap<_, _>>().serialize(serializer)
}

pub(crate) fn identity<T: Serialize>(value: &T) -> Result<u128, AnimationStateError> {
    acacia_binary::typed_payload::encode("acacia.animation.state.identity", value)
        .map(|bytes| xxhash_rust::xxh3::xxh3_128(&bytes))
        .map_err(|error| AnimationStateError::Invalid(error.to_string()))
}
