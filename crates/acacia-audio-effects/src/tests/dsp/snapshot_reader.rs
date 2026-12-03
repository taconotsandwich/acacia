use super::*;

fn encode<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_stdvec(value).unwrap()
}

#[test]
fn a_sequence_reports_its_length_and_yields_its_values_in_order() {
    let bytes = encode(&(3_usize, 0.5_f32, -1.0_f32, 2.0_f32, 7_u8));
    let mut reader = Reader::from_bytes(&bytes);
    let samples = reader.samples(3).unwrap();
    assert_eq!(samples.len(), 3);
    assert!(!samples.is_empty());
    assert_eq!(samples.iter().collect::<Vec<_>>(), [0.5, -1.0, 2.0]);
    let mut copied = [0.0; 3];
    samples.copy_to(&mut copied);
    assert_eq!(copied, [0.5, -1.0, 2.0]);
    assert_eq!(reader.read::<u8>().unwrap(), 7);
    reader.finish().unwrap();
}

#[test]
fn an_empty_sequence_is_empty_and_consumes_only_its_count() {
    let bytes = encode(&(0_usize, 9_u8));
    let mut reader = Reader::from_bytes(&bytes);
    let empty = reader.bounded_sequence::<f32>(4, |_, _| true).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.iter().count(), 0);
    assert_eq!(reader.read::<u8>().unwrap(), 9);
    reader.finish().unwrap();
}

#[test]
fn sequences_reject_a_wrong_or_excessive_count_and_invalid_values() {
    let bytes = encode(&(2_usize, 1.0_f32, f32::NAN));
    assert!(Reader::from_bytes(&bytes).samples(3).is_err());
    assert!(Reader::from_bytes(&bytes).samples(2).is_err());
    assert!(
        Reader::from_bytes(&bytes)
            .bounded_sequence::<f32>(1, |_, _| true)
            .is_err()
    );
    let any = Reader::from_bytes(&bytes)
        .bounded_sequence::<f32>(2, |_, _| true)
        .unwrap();
    assert_eq!(any.len(), 2);
    assert!(Reader::from_bytes(&encode(&(2_usize, 1.0_f32))).samples(2).is_err());
    assert!(Reader::from_bytes(&encode(&1_u8)).finish().is_err());
}
