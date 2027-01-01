use super::*;

#[test]
fn all_keys_match_key_names_order_and_codes() {
    assert_eq!(Key::ALL.len(), KEY_NAMES.len());
    for (index, (&key, &name)) in Key::ALL.iter().zip(KEY_NAMES.iter()).enumerate() {
        assert_eq!(key as usize, index + 1);
        assert_eq!(key.code(), name);
        assert_eq!(key.to_string(), name);
        assert_eq!(key.path(), format!("Keyboard/{name}"));
        assert_eq!(Key::from_code(name), Some(key));
        assert_eq!(Key::from_index(index + 1), Some(key));
        assert_eq!(KEY_PATHS[index], key.path());
    }
    assert_eq!(Key::from_code("NotAKey"), None);
    assert_eq!(Key::from_index(195), None);
}

#[test]
fn the_unset_key_is_zero_and_names_no_control() {
    assert_eq!(Key::default(), Key::None);
    assert_eq!(Key::None as usize, 0);
    assert_eq!(Key::from_index(0), Some(Key::None));
    assert_eq!(Key::None.code(), "");
    assert_eq!(Key::None.path(), "");
    assert_eq!(Key::from_code("None"), None);
    assert_eq!(Key::from_code(""), None);
    assert!(!Key::ALL.contains(&Key::None));
}
