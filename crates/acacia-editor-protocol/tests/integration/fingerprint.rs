use acacia_editor_protocol::routes::registry_fingerprint;

#[test]
fn the_registry_fingerprint_is_sixteen_hex_digits_and_repeatable() {
    crate::initialize_editor_registry();
    let fingerprint = registry_fingerprint();

    assert_eq!(fingerprint.len(), 16, "{fingerprint}");
    assert!(
        fingerprint.chars().all(|digit| digit.is_ascii_hexdigit()),
        "{fingerprint}"
    );
    assert_eq!(fingerprint, registry_fingerprint());
}
