use super::*;
use acacia_engine_identity::EngineBuildIdentity;

#[test]
fn native_build_keys_separate_engine_toolchain_host_and_target() {
    let root = tempfile::tempdir().unwrap();
    let engine = EngineSource {
        root: root.path().to_path_buf(),
        identity: EngineBuildIdentity::new("0.1.0".into(), "a".repeat(40), false).unwrap(),
    };
    let toolchain = Toolchain {
        selection: Some("pinned-toolchain".into()),
        rustc: "compiler build one".into(),
        cargo: "cargo build one".into(),
        host: "x86_64-unknown-linux-gnu".into(),
    };
    let original = key(&engine, &toolchain, None).unwrap();
    assert_eq!(
        original,
        key(&engine, &toolchain, Some(&toolchain.host)).unwrap()
    );
    let mut changed = engine.clone();
    changed.identity = EngineBuildIdentity::new("0.1.0".into(), "b".repeat(40), false).unwrap();
    assert_ne!(original, key(&changed, &toolchain, None).unwrap());
    changed.identity = EngineBuildIdentity::new("0.1.0".into(), "a".repeat(40), true).unwrap();
    assert_ne!(original, key(&changed, &toolchain, None).unwrap());
    let other = tempfile::tempdir().unwrap();
    changed = engine.clone();
    changed.root = other.path().to_path_buf();
    assert_ne!(original, key(&changed, &toolchain, None).unwrap());
    for changed in [
        Toolchain {
            selection: Some("another-toolchain".into()),
            ..toolchain.clone()
        },
        Toolchain {
            rustc: "compiler build two".into(),
            ..toolchain.clone()
        },
        Toolchain {
            cargo: "cargo build two".into(),
            ..toolchain.clone()
        },
        Toolchain {
            host: "aarch64-unknown-linux-gnu".into(),
            ..toolchain.clone()
        },
    ] {
        assert_ne!(original, key(&engine, &changed, None).unwrap());
    }
    assert_ne!(
        original,
        key(&engine, &toolchain, Some("aarch64-unknown-linux-gnu")).unwrap()
    );
}
