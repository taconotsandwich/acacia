use super::*;

#[test]
fn dropping_a_blob_advances_the_generation() {
    let blob = FixedFieldBlob::new(vec![1, 2, 3, 4]);
    let before = current_fixed_field_blob_generation();

    drop(blob);

    // Other tests free blobs too, so the generation only has to move forward.
    assert!(current_fixed_field_blob_generation() > before);
}

#[test]
fn moving_a_blob_keeps_its_address() {
    let blob = FixedFieldBlob::new(vec![7; 16]);
    let address = blob.address();
    let mut moved = Vec::with_capacity(1);
    moved.push(blob);
    moved.reserve(1024);

    assert_eq!(moved[0].address(), address);
    assert_eq!(moved[0].as_slice(), &[7; 16]);
}

#[test]
fn a_clone_owns_its_own_bytes() {
    let mut blob = FixedFieldBlob::new(vec![1, 2]);
    let clone = blob.clone();

    blob.as_mut_slice()[0] = 9;

    assert_ne!(clone.address(), blob.address());
    assert_eq!(clone.as_slice(), &[1, 2]);
    assert_eq!(blob.as_slice(), &[9, 2]);
}
