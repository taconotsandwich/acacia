use super::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn platform_build_passes_profile_overrides_to_the_cli() {
    let root = tempfile::tempdir().unwrap();
    let cli = root.path().join("cli");
    std::fs::write(&cli, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").unwrap();
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    let params = PlatformBuildParams {
        project_dir: root.path().into(),
        acacia_bin: cli,
        options: super::super::PlayerBuildOptions {
            profile: "release".into(),
            target: Some("linux".into()),
            output_path: Some("artifacts/player".into()),
            startup_node_asset: Some("assets/start.acacia".into()),
            aot: Some(true),
            ..Default::default()
        },
        run: false,
    };
    let mut lines = Vec::new();
    run_platform_build_blocking(&params, &BuildCancelHandle::new(), |line| lines.push(line))
        .unwrap();
    assert_eq!(
        lines,
        super::super::player_build_args(&root.path().to_string_lossy(), &params.options)
    );
    let mut run = params;
    run.run = true;
    assert!(matches!(
        run_platform_build_blocking(&run, &BuildCancelHandle::new(), |_| {}),
        Err(PlatformBuildError::InvalidOptions(_))
    ));
}
