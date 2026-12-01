use super::*;

// In tests, T can be a simple type like u32 or String.

#[test]
fn insert_and_get() {
    let mut map = SlotMap::<String>::new("test");
    let h = map.insert("hello".to_string());
    assert_eq!(map.get(h).unwrap(), "hello");
}

#[test]
fn insert_and_get_mut() {
    let mut map = SlotMap::<String>::new("test");
    let h = map.insert("hello".to_string());
    *map.get_mut(h).unwrap() = "world".to_string();
    assert_eq!(map.get(h).unwrap(), "world");
}

#[test]
fn len_tracks_live_entries() {
    let mut map = SlotMap::<u32>::new("test");
    assert_eq!(map.len(), 0);
    let a = map.insert(1);
    let _b = map.insert(2);
    assert_eq!(map.len(), 2);
    map.remove(a).unwrap();
    assert_eq!(map.len(), 1);
}

#[test]
fn remove_returns_value() {
    let mut map = SlotMap::<String>::new("test");
    let h = map.insert("data".to_string());
    let val = map.remove(h).unwrap();
    assert_eq!(val, "data");
}

#[test]
fn stale_handle_returns_error() {
    let mut map = SlotMap::<u32>::new("buffer");
    let h = map.insert(42);
    map.remove(h).unwrap();
    let err = map.get(h).unwrap_err();
    match err {
        GpuError::InvalidHandle { kind, .. } => assert_eq!(kind, "buffer"),
        _ => panic!("expected InvalidHandle"),
    }
}

#[test]
fn generation_increments_on_remove() {
    let mut map = SlotMap::<u32>::new("test");
    let h1 = map.insert(1);
    assert_eq!(h1.generation(), 1);
    map.remove(h1).unwrap();
    let h2 = map.insert(2);
    assert_eq!(h2.generation(), 2);
    assert_eq!(h2.index(), h1.index());
}

#[test]
fn index_reuse_via_free_list() {
    let mut map = SlotMap::<u32>::new("test");
    let h1 = map.insert(10);
    let _h2 = map.insert(20);
    let idx1 = h1.index();
    map.remove(h1).unwrap();
    let h3 = map.insert(30);
    assert_eq!(h3.index(), idx1);
    assert_eq!(map.get(h3).unwrap(), &30);
}

#[test]
fn out_of_bounds_index() {
    let map = SlotMap::<u32>::new("test");
    let fake: Handle<u32> = Handle::from_parts(999, 1).unwrap();
    assert!(map.get(fake).is_err());
}

#[test]
fn double_remove_returns_error() {
    let mut map = SlotMap::<u32>::new("test");
    let h = map.insert(42);
    map.remove(h).unwrap();
    assert!(map.remove(h).is_err());
}

#[test]
fn a_handle_rebuilt_from_arbitrary_bits_finds_only_a_live_entry() {
    let mut map = SlotMap::<u32>::new("test");
    let live = map.insert(7);
    let stale = map.insert(8);
    map.remove(stale).unwrap();
    assert_eq!(map.get(Handle::from_bits(live.to_bits()).unwrap()).unwrap(), &7);
    assert!(Handle::<u32>::from_bits(Handle::<u32>::PLACEHOLDER.to_bits()).is_none());
    assert!(Handle::<u32>::from_bits(live.to_bits() ^ (1 << 32)).is_none());
    for forged in [
        Handle::<u32>::from_bits(stale.to_bits()).unwrap(),
        Handle::<u32>::from_bits(live.to_bits() ^ (1 << 33)).unwrap(),
        Handle::<u32>::PLACEHOLDER,
        Handle::<u32>::from_bits(u64::MAX).unwrap(),
    ] {
        assert!(map.get(forged).is_err(), "{forged:?} finds nothing");
        assert!(map.get_mut(forged).is_err(), "{forged:?} finds nothing");
        assert!(map.remove(forged).is_err(), "{forged:?} removes nothing");
    }
    assert_eq!(map.get(live).unwrap(), &7);
}
