use serde::{Serialize, Serializer, ser::SerializeSeq};

pub struct BorrowedSampleBits<'a>(pub &'a [f32]);

impl Serialize for BorrowedSampleBits<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for sample in self.0 {
            sequence.serialize_element(&sample.to_bits())?;
        }
        sequence.end()
    }
}
