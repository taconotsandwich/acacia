use serde::{Serialize, Serializer};
use std::collections::{BTreeMap, HashMap};

/// Runtime lookup tables retain their normal representation. Their wire order is
/// canonical, so allocator/hash seeds do not affect snapshot bytes or identities.
pub fn ordered_map<K: Serialize + Ord, V: Serialize, S: Serializer>(
    map: &HashMap<K, V>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    map.iter().collect::<BTreeMap<_, _>>().serialize(serializer)
}
