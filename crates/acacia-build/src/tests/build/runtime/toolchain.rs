use super::*;
use crate::toolchain_test_support::check;
#[test]
fn runtime_uses_engine_toolchain() {
    check(|root| {
        runtime_command(
            &crate::toolchain_test_support::context(root),
            root,
            "x86_64-unknown-linux-gnu",
            &root.join("target"),
            true,
            None,
            &PackedNodeCapabilities::default(),
        )
        .unwrap()
        .0
    });
}

#[test]
fn runtime_commands_select_the_target_profile_and_scope_overrides() {
    use std::ffi::OsStr;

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
        let (command, _) = runtime_command(
            &ctx,
            dir.path(),
            ctx.rust_target(),
            &dir.path().join("target"),
            false,
            None,
            &PackedNodeCapabilities::default(),
        )
        .unwrap();
        let args = command.get_args().collect::<Vec<_>>();
        assert!(args.windows(2).any(|pair| pair == ["--profile", expected]));
        assert_eq!(ctx.runtime_cargo_profile(), expected);
        let overrides = command
            .get_envs()
            .filter(|(key, _)| key.to_string_lossy().starts_with("CARGO_PROFILE_"))
            .collect::<Vec<_>>();
        if profile == BuildProfile::Dev {
            assert!(overrides.is_empty());
        } else {
            let prefix = if target == TargetPlatform::Web {
                "CARGO_PROFILE_WEB_RELEASE_"
            } else {
                "CARGO_PROFILE_RELEASE_"
            };
            assert_eq!(overrides.len(), 4);
            assert!(
                overrides
                    .iter()
                    .all(|(key, _)| key.to_string_lossy().starts_with(prefix))
            );
            assert!(overrides.iter().any(|(key, value)| {
                *key == OsStr::new(&format!("{prefix}OPT_LEVEL")) && *value == Some(OsStr::new("s"))
            }));
        }
    }
}
