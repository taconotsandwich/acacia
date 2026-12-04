use super::*;

#[test]
fn processor_names_of_one_to_256_bytes_are_accepted() {
    for name in ["reverb", "a", " padded "] {
        assert!(validate_processor_name(name).is_ok(), "{name:?}");
    }
    assert!(validate_processor_name(&"a".repeat(256)).is_ok());
    assert!(validate_processor_name(&"é".repeat(128)).is_ok());
}

#[test]
fn blank_overlong_and_nul_processor_names_are_rejected() {
    let overlong = "a".repeat(257);
    let overlong_multibyte = "é".repeat(129);
    for invalid in [
        "",
        "   ",
        "\t\n",
        "bad\0name",
        overlong.as_str(),
        overlong_multibyte.as_str(),
    ] {
        assert!(
            matches!(
                validate_processor_name(invalid),
                Err(acacia_audio_core::AudioError::InvalidParameter {
                    name: "native audio processor",
                    ..
                })
            ),
            "{invalid:?}"
        );
    }
}
