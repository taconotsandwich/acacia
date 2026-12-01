use super::*;

#[test]
fn all_194_keys_match_key_names_order_and_codes() {
    assert_eq!(Key::ALL.len(), 194);
    assert_eq!(KEY_NAMES.len(), 194);
    for (index, (&key, &name)) in Key::ALL.iter().zip(KEY_NAMES.iter()).enumerate() {
        assert_eq!(key as usize, index);
        assert_eq!(key.code(), name);
        assert_eq!(key.to_string(), name);
        assert_eq!(Key::from_code(name), Some(key));
        assert_eq!(Key::from_index(index), Some(key));
    }
    assert_eq!(Key::from_code("NotAKey"), None);
    assert_eq!(Key::from_index(194), None);
}
