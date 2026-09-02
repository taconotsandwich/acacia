#[test]
fn packed_player_tier_selects_the_claimed_host_capability() {
    const TEST: &str = "packed_lifecycle::packed_catalog_drives_full_player_lifecycle";
    let expected_args = vec![
        "test",
        "--locked",
        "-p",
        "acacia-video",
        "--lib",
        TEST,
        "--",
        "--ignored",
        "--exact",
        "--test-threads=1",
        "--nocapture",
    ];
    let steps = VerifyTier::PackedPlayer.steps();
    assert_eq!(steps.len(), 1);
    let step = &steps[0];

    let expected = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        (
            "video.packed-lifecycle-macos",
            "packed video lifecycle (aarch64-apple-darwin)",
            Some("macos"),
        )
    } else if cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    )) {
        (
            "video.packed-lifecycle-linux",
            "packed video lifecycle (x86_64-unknown-linux-gnu)",
            Some("linux"),
        )
    } else {
        (
            "video.packed-lifecycle-host",
            "packed video lifecycle (requires aarch64-apple-darwin or x86_64-unknown-linux-gnu)",
            None,
        )
    };

    assert_eq!(step.id.as_str(), expected.0);
    assert_eq!(step.name, expected.1);
    assert_eq!(step.args, expected_args);
    assert_eq!(step.kind, StepKind::Command);
    assert_eq!(
        step.evidence_policy.required_capability(),
        Some(RequiredCapabilityKind::PackedPlayerHost)
    );
    assert_eq!(
        step.env
            .iter()
            .find(|(key, _)| *key == "ACACIA_VIDEO_PACKED_PLATFORM")
            .map(|(_, value)| *value),
        expected.2
    );
    assert!(step.env.contains(&("RUST_TEST_THREADS", "1")));
    assert!(step.no_cache);
    assert_eq!(step.timeout, Duration::from_secs(3_600));
    assert!(!VerifyTier::PackedPlayer.is_aggregate());
    assert!(VerifyTier::PackedPlayer.host_requirement_error().is_none());
}

#[test]
fn packed_video_lifecycle_aggregate_rows_are_scoped_to_claimed_hosts() {
    for (tier, id, host, platform, name) in [
        (
            mac_steps(),
            "video.packed-lifecycle-macos",
            HostPlatform::MacOsAarch64,
            "macos",
            "packed video lifecycle (aarch64-apple-darwin)",
        ),
        (
            linux_steps(),
            "video.packed-lifecycle-linux",
            HostPlatform::LinuxX86_64,
            "linux",
            "packed video lifecycle (x86_64-unknown-linux-gnu)",
        ),
    ] {
        let step = tier
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("native tier is missing `{id}`"));

        assert_eq!(step.name, name);
        assert_eq!(step.kind, StepKind::HostRequired(host));
        assert_eq!(
            step.evidence_policy.required_capability(),
            Some(RequiredCapabilityKind::PackedPlayerHost)
        );
        assert!(step
            .env
            .contains(&("ACACIA_VIDEO_PACKED_PLATFORM", platform)));
    }

    assert!(!headless_validation_steps()
        .iter()
        .any(|step| step.id.as_str().starts_with("video.packed-lifecycle")));
    assert!(!windows_steps()
        .iter()
        .any(|step| step.id.as_str().starts_with("video.packed-lifecycle")));
    let all = all_steps();
    for id in [
        "video.packed-lifecycle-macos",
        "video.packed-lifecycle-linux",
    ] {
        assert_eq!(
            all.iter().filter(|step| step.id.as_str() == id).count(),
            1,
            "all tier must contain exactly one `{id}` row"
        );
    }
    assert!(!all
        .iter()
        .any(|step| step.id.as_str() == "video.packed-lifecycle-windows"));
}
