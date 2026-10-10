use std::fmt;
use std::mem::{size_of, size_of_val};

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserializer, Serializer};

pub(super) fn serialize<S>(words: &[u32], serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let mut bytes = Vec::with_capacity(size_of_val(words));
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    serializer.serialize_bytes(&bytes)
}

pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u32>, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_byte_buf(PackedWordsVisitor)
}

struct PackedWordsVisitor;

impl<'de> Visitor<'de> for PackedWordsVisitor {
    type Value = Vec<u32>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a byte array containing little-endian u32 words")
    }

    fn visit_bytes<E>(self, bytes: &[u8]) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        decode_words(bytes)
    }

    fn visit_byte_buf<E>(self, bytes: Vec<u8>) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        decode_words(&bytes)
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut bytes = Vec::with_capacity(sequence.size_hint().unwrap_or(0));
        while let Some(byte) = sequence.next_element::<u8>()? {
            bytes.push(byte);
        }
        decode_words(&bytes)
    }
}

fn decode_words<E>(bytes: &[u8]) -> Result<Vec<u32>, E>
where
    E: de::Error,
{
    if !bytes.len().is_multiple_of(size_of::<u32>()) {
        return Err(E::custom(format_args!(
            "packed u32 byte length {} is not divisible by {}",
            bytes.len(),
            size_of::<u32>(),
        )));
    }
    Ok(bytes
        .as_chunks::<{ size_of::<u32>() }>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect())
}
