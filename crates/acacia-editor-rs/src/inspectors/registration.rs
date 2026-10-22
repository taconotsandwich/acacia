// The attribute's canonical key and the declaring crate's identity are const
// digests, so typed and string registrations participate in the same guard.
#[doc(hidden)]
pub struct FieldDrawerAttributeKey<const KEY: u128>;

#[doc(hidden)]
pub trait OneFieldDrawerPerAttributeAtThisLevel<const LEVEL: u128, Drawer> {}
