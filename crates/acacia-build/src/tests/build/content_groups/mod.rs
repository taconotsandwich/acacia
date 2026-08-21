use super::*;

/// Empty/unset content-group compression: dev is pinned to Lz4 for load
/// speed; release follows the `[build.release].pack_compression` knob,
/// whose default is zstd (the former dist behavior).
#[test]
fn unset_default_is_profile_and_knob_driven() {
    let default_knobs = BuildReleaseSection::default();
    assert_eq!(
        default_compression_for(BuildProfile::Dev, &default_knobs),
        Compression::Lz4
    );
    assert_eq!(
        default_compression_for(BuildProfile::Release, &default_knobs),
        Compression::Zstd
    );

    for (knob, expected) in [
        (PackCompression::None, Compression::None),
        (PackCompression::Lz4, Compression::Lz4),
        (PackCompression::Zstd, Compression::Zstd),
    ] {
        let release = BuildReleaseSection {
            pack_compression: knob,
            ..BuildReleaseSection::default()
        };
        assert_eq!(
            default_compression_for(BuildProfile::Release, &release),
            expected
        );
        // Dev packing ignores the release knob entirely.
        assert_eq!(
            default_compression_for(BuildProfile::Dev, &release),
            Compression::Lz4
        );
    }
}

/// The full matrix: {dev, release} x {unset, lz4, zstd, none}. Only the
/// unset column tracks the profile; explicit settings are always honored
/// verbatim regardless of profile.
#[test]
fn parse_compression_matrix() {
    for profile in [BuildProfile::Dev, BuildProfile::Release] {
        let default = default_compression_for(profile, &BuildReleaseSection::default());

        // Unset follows the profile default.
        assert_eq!(
            parse_compression("g", "", default).unwrap(),
            default,
            "unset should follow profile {profile:?}"
        );
        // Whitespace/case-only settings are treated as unset.
        assert_eq!(parse_compression("g", "  ", default).unwrap(), default);

        // Explicit settings ignore the profile default entirely.
        assert_eq!(
            parse_compression("g", "lz4", default).unwrap(),
            Compression::Lz4
        );
        assert_eq!(
            parse_compression("g", "ZSTD", default).unwrap(),
            Compression::Zstd
        );
        assert_eq!(
            parse_compression("g", "none", default).unwrap(),
            Compression::None
        );

        // Unknown values still error.
        assert!(parse_compression("g", "brotli", default).is_err());
    }
}

/// Zstd encode level is level 19 for `release`, level 3 for `dev`.
#[test]
fn zstd_level_is_profile_driven() {
    assert_eq!(
        zstd_level_for(BuildProfile::Dev),
        acacia_loader::DEFAULT_ZSTD_LEVEL
    );
    assert_eq!(
        zstd_level_for(BuildProfile::Release),
        acacia_loader::MAX_ZSTD_LEVEL
    );
    assert_eq!(acacia_loader::MAX_ZSTD_LEVEL, 19);
    assert_eq!(acacia_loader::DEFAULT_ZSTD_LEVEL, 3);
}
