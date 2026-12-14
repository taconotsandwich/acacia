    use super::{DynamicFieldValue, DynamicScriptFields};
    use crate::field_map::{
        DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_F32, DYNAMIC_TAG_I32, DYNAMIC_TAG_QUATERNION,
        DYNAMIC_TAG_STRING, DYNAMIC_TAG_VECTOR2, DictionaryUpsertOutcome, FIELD_TAG_NODE_REF, HashCollectionError,
    };

    fn dictionary_i32(entries: &[(i32, i32)]) -> Vec<u8> {
        let mut bytes = (entries.len() as i32).to_le_bytes().to_vec();
        for (key, value) in entries {
            bytes.extend_from_slice(&key.to_le_bytes());
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    fn set_f32(values: &[f32]) -> Vec<u8> {
        let mut bytes = (values.len() as i32).to_le_bytes().to_vec();
        for value in values {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    fn encoded_string(value: Option<&str>) -> Vec<u8> {
        let Some(value) = value else {
            return (-1i32).to_le_bytes().to_vec();
        };
        let mut bytes = (value.len() as i32).to_le_bytes().to_vec();
        bytes.extend_from_slice(value.as_bytes());
        bytes
    }

