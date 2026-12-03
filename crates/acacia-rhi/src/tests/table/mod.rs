use crate::{BufferHandle, ObjectKind, TextureHandle};

use super::Table;

#[test]
fn stale_generation_is_rejected_after_slot_reuse() {
    let mut table = Table::new(ObjectKind::Buffer, 1);
    let first: BufferHandle = table.insert(11);
    assert_eq!(table.remove(first).expect("first handle is live"), 11);
    let second: BufferHandle = table.insert(22);
    assert_eq!(first.index(), second.index());
    assert_ne!(first.generation(), second.generation());
    assert!(table.get(first).is_err());
    assert_eq!(table.get(second).copied().expect("second is live"), 22);
}

#[test]
fn every_earlier_handle_stays_stale_as_a_slot_is_reused() {
    let mut table = Table::new(ObjectKind::Buffer, 5);
    let mut earlier: Vec<BufferHandle> = Vec::new();
    for value in 0..4 {
        let handle: BufferHandle = table.insert(value);
        assert_eq!(handle.generation() >> 24, 5, "the top byte is the table's tag");
        for stale in &earlier {
            assert_eq!(stale.index(), handle.index());
            assert!(table.get(*stale).is_err(), "an earlier handle resolved again");
        }
        assert_eq!(table.remove(handle).expect("the newest handle is live"), value);
        earlier.push(handle);
    }
}

#[test]
fn per_kind_generation_tags_reject_retyped_bits() {
    let mut buffers = Table::new(ObjectKind::Buffer, 1);
    let mut textures = Table::new(ObjectKind::Texture, 2);
    let buffer: BufferHandle = buffers.insert(3);
    let _texture: TextureHandle = textures.insert(4);
    let forged = TextureHandle::from_bits(buffer.to_bits()).expect("bits have a generation");
    assert!(textures.get(forged).is_err());
    assert!(buffers.contains(BufferHandle::from_bits(buffer.to_bits()).unwrap()));
}
