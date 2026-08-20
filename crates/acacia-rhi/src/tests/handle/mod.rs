use super::{BufferHandle, TextureHandle};

#[test]
fn handle_parts_round_trip() {
    let handle = BufferHandle::from_parts(42, 7).expect("generation is live");
    assert_eq!(handle.index(), 42);
    assert_eq!(handle.generation(), 7);
    assert_eq!(BufferHandle::from_bits(handle.to_bits()), Some(handle));
}

#[test]
fn generation_zero_is_not_live() {
    assert!(BufferHandle::from_parts(1, 0).is_none());
    assert!(BufferHandle::from_bits(1).is_none());
    assert_eq!(BufferHandle::PLACEHOLDER.generation(), 0);
}

#[test]
fn marker_types_do_not_change_layout() {
    let buffer = BufferHandle::from_parts(3, 2).expect("generation is live");
    let texture = TextureHandle::from_parts(3, 2).expect("generation is live");
    assert_eq!(buffer.to_bits(), texture.to_bits());
    assert_eq!(std::mem::size_of::<BufferHandle>(), 8);
    assert_eq!(std::mem::size_of::<TextureHandle>(), 8);
}
