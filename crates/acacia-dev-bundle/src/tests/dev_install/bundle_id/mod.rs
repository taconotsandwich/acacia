use super::*;

#[test]
fn accepts_only_exact_bundle_ids() {
    for valid in ["a", "dev", "dev-2d", "nightly_3d", &"a".repeat(64)] {
        assert_eq!(BundleId::parse(valid).unwrap().as_str(), valid);
    }
    for invalid in [
        "",
        "Dev",
        "-dev",
        "_dev",
        "dev.bundle",
        "dev/bundle",
        "dev bundle",
        &"a".repeat(65),
    ] {
        assert!(BundleId::parse(invalid).is_err(), "accepted {invalid:?}");
    }
}
