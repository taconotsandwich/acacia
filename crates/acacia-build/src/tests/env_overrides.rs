use super::*;

#[test]
fn env_overrides_read_the_codesign_identity_through_the_given_lookup() {
    let overrides = EnvOverrides::read(|name| {
        (name == EnvOverrides::CODESIGN_IDENTITY).then(|| OsString::from("Developer ID"))
    });
    assert_eq!(overrides.codesign_identity.as_deref(), Some("Developer ID"));
    assert_eq!(EnvOverrides::read(|_| None), EnvOverrides::default());
}

#[test]
fn env_overrides_read_the_notarize_profile_through_the_given_lookup() {
    let overrides = EnvOverrides::read(|name| {
        (name == EnvOverrides::NOTARIZE_PROFILE).then(|| OsString::from("acacia-notary"))
    });
    assert_eq!(overrides.notarize_profile.as_deref(), Some("acacia-notary"));
    assert_eq!(overrides.codesign_identity, None);
}

#[cfg(unix)]
#[test]
fn a_codesign_identity_that_is_not_utf8_counts_as_unset() {
    use std::os::unix::ffi::OsStringExt;
    let overrides = EnvOverrides::read(|_| Some(OsString::from_vec(vec![0xFF])));
    assert_eq!(overrides.codesign_identity, None);
}

#[cfg(unix)]
#[test]
fn a_notarize_profile_that_is_not_utf8_counts_as_unset() {
    use std::os::unix::ffi::OsStringExt;
    let overrides = EnvOverrides::read(|name| {
        (name == EnvOverrides::NOTARIZE_PROFILE).then(|| OsString::from_vec(vec![0xFF]))
    });
    assert_eq!(overrides.notarize_profile, None);
}
