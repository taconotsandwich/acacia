use super::*;
use crate::toolchain_test_support::check;
#[test]
fn embedded_host_uses_engine_toolchain() {
    check(|root| {
        host_command(
            &crate::toolchain_test_support::context(root),
            root,
            &root.join("../host"),
            &root.join("target"),
            true,
            None,
        )
        .unwrap()
    });
}

#[test]
fn runtime_commands_select_the_target_profile_and_scope_overrides() {
    for (profile, target, expected) in [
        (BuildProfile::Dev, TargetPlatform::Web, "dev"),
        (BuildProfile::Release, TargetPlatform::Web, "web-release"),
        (
            BuildProfile::Release,
            TargetPlatform::detect_host(),
            "release",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("acacia.toml"),
            "[project]\nname = 'profile-test'\n[engine]\nversion = '0.1.0'\n[engine.packages]\nenabled = []\n",
        )
        .unwrap();
        let ctx = BuildContext::new(dir.path(), profile, target).unwrap();
        std::fs::create_dir_all(ctx.build_dir.join("data")).unwrap();
        std::fs::write(
            ctx.build_dir.join("data/catalog.bin"),
            acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
        )
        .unwrap();
        let command = host_command(
            &ctx,
            dir.path(),
            &dir.path().join("host"),
            &dir.path().join("target"),
            false,
            None,
        )
        .unwrap();
        let args = command.get_args().collect::<Vec<_>>();
        assert!(args.windows(2).any(|pair| pair == ["--profile", expected]));
        assert_eq!(ctx.runtime_cargo_profile(), expected);
        let overrides = command
            .get_envs()
            .filter(|(key, _)| key.to_string_lossy().starts_with("CARGO_PROFILE_"))
            .collect::<Vec<_>>();
        assert!(overrides.is_empty());
    }
}
