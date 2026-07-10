use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// Process-monotonic source of per-field change stamps. Every
/// [`DynamicScriptFields::set`] draws the next value, so a stamp uniquely
/// identifies one write across the whole process image. A managed string-field
/// cache reads a field's current stamp through the version probe and skips
/// re-materialising the bytes into a `string` while the stamp is unchanged.
///
/// Stamps start at 1 so `0` is a reserved "absent" sentinel: the version probe
/// reports `0` for a field with no stored value, which the managed getter maps
/// to `null` without an extra copy-out call.
static NEXT_DYNAMIC_VERSION: AtomicU64 = AtomicU64::new(1);

fn next_dynamic_version() -> u64 {
    NEXT_DYNAMIC_VERSION.fetch_add(1, Ordering::Relaxed)
}

/// Encoding used for an ECS-backed dynamic serialized field value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DynamicFieldEncoding {
    /// Generated managed binary format for efficient runtime sync.
    Binary = 0,
}

impl DynamicFieldEncoding {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Binary),
            _ => None,
        }
    }
}

/// One dynamic serialized field value.
///
/// `version` is a monotonic change stamp assigned by
/// [`DynamicScriptFields::set`]; it is metadata carried alongside the value, not
/// part of value identity. Two values with equal `encoding` and `bytes` are
/// equal regardless of their stamps, so equality assertions and the wire format
/// are unaffected by the caching machinery.
#[derive(Debug, Clone)]
pub struct DynamicFieldValue {
    pub encoding: DynamicFieldEncoding,
    pub bytes: Vec<u8>,
    pub version: u64,
}

impl PartialEq for DynamicFieldValue {
    fn eq(&self, other: &Self) -> bool {
        self.encoding == other.encoding && self.bytes == other.bytes
    }
}

impl Eq for DynamicFieldValue {}

impl DynamicFieldValue {
    /// Construct a value with the stamp left at `0`. The stamp is overwritten
    /// with a fresh monotonic value the moment the value is stored through
    /// [`DynamicScriptFields::set`], so callers never mint stamps themselves.
    pub fn binary(bytes: Vec<u8>) -> Self {
        Self {
            encoding: DynamicFieldEncoding::Binary,
            bytes,
            version: 0,
        }
    }
}

/// ECS component storing variable-size serialized fields for attached scripts.
///
/// Fixed-size fields stay in the generated field blob component. This component
/// holds fields that cannot live in a fixed-layout struct, such as strings,
/// lists, arrays, and dictionaries.
#[derive(Debug, Clone, Default)]
pub struct DynamicScriptFields {
    pub scripts: HashMap<u64, HashMap<String, DynamicFieldValue>>,
}

impl DynamicScriptFields {
    pub fn is_empty(&self) -> bool {
        self.scripts.values().all(HashMap::is_empty)
    }

    pub fn get(&self, type_id: u64, field_name: &str) -> Option<&DynamicFieldValue> {
        self.scripts.get(&type_id)?.get(field_name)
    }

    /// The current change stamp of one dynamic field, or `None` when the script
    /// has no value stored for `field_name`. The FFI version probe reports the
    /// `None` case as the reserved `0` sentinel; every stored value carries a
    /// stamp of at least 1 because [`set`](Self::set) always assigns one.
    pub fn get_version(&self, type_id: u64, field_name: &str) -> Option<u64> {
        Some(self.scripts.get(&type_id)?.get(field_name)?.version)
    }

    pub fn set(&mut self, type_id: u64, field_name: String, mut value: DynamicFieldValue) {
        value.version = next_dynamic_version();
        self.scripts
            .entry(type_id)
            .or_default()
            .insert(field_name, value);
    }

    pub fn remove_script(&mut self, type_id: u64) {
        self.scripts.remove(&type_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_assigns_a_nonzero_monotonic_stamp() {
        let mut fields = DynamicScriptFields::default();

        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![1]));
        let first = fields.get_version(7, "Name").expect("field is present");
        assert!(
            first >= 1,
            "stored fields must never carry the absent sentinel"
        );

        // A second write of the same field advances the stamp: an unchanged
        // managed cache must be able to observe the mutation as a stamp change.
        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![2]));
        let second = fields.get_version(7, "Name").expect("field is present");
        assert!(second > first, "each set must advance the change stamp");
    }

    #[test]
    fn get_version_is_none_for_an_absent_field() {
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![1]));

        assert_eq!(fields.get_version(7, "Missing"), None);
        assert_eq!(fields.get_version(99, "Name"), None);
    }

    #[test]
    fn value_equality_ignores_the_change_stamp() {
        let mut a = DynamicFieldValue::binary(vec![1, 2, 3]);
        let mut b = DynamicFieldValue::binary(vec![1, 2, 3]);
        a.version = 1;
        b.version = 999;
        assert_eq!(a, b, "stamp is metadata, not part of value identity");

        b.bytes = vec![9];
        assert_ne!(a, b, "differing bytes are unequal regardless of stamp");
    }

    #[test]
    fn clone_preserves_stored_stamps() {
        let mut fields = DynamicScriptFields::default();
        fields.set(7, "Name".into(), DynamicFieldValue::binary(vec![1]));
        let version = fields.get_version(7, "Name").unwrap();

        let cloned = fields.clone();
        assert_eq!(cloned.get_version(7, "Name"), Some(version));
    }
}
