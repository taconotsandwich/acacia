use super::*;

#[test]
fn all_keys_match_key_names_order_and_codes() {
    assert_eq!(Key::ALL.len(), KEY_NAMES.len());
    for (index, (&key, &name)) in Key::ALL.iter().zip(KEY_NAMES.iter()).enumerate() {
        assert_eq!(key as usize, index);
        assert_eq!(key.code(), name);
        assert_eq!(key.to_string(), name);
        assert_eq!(Key::from_code(name), Some(key));
        assert_eq!(Key::from_index(index), Some(key));
        assert_eq!(KEY_PATHS[index], format!("Keyboard/{name}"));
    }
    assert_eq!(Key::from_code("NotAKey"), None);
    assert_eq!(Key::from_index(194), None);
}
